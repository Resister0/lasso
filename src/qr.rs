//! QR codes and barcodes in the box (the tool strip's QR button, key Q): every code in the picture is read and its
//! text goes to the clipboard. rxing = the Rust port of ZXing, only its readers.

use crate::shapes::Pic;

/// One code found in the picture
#[derive(Clone, Debug, PartialEq)]
pub struct Code {
    pub text: String,
    /// "QR code", "EAN-13", ...
    pub kind: String,
}

/// Every QR code / barcode in the picture, top to bottom. Light codes on a dark page are found too.
pub fn read(pic: &Pic) -> Vec<Code> {
    if pic.w < 8 || pic.h < 8 {
        return vec![];
    }
    let luma = luma(pic);
    let mut hints = rxing::DecodeHints { TryHarder: Some(true), AlsoInverted: Some(true), ..Default::default() };
    let found = rxing::helpers::detect_multiple_in_luma_with_hints(luma.clone(), pic.w, pic.h, &mut hints).unwrap_or_default();
    // the multi reader can miss a lone code that fills the box (a QR cropped tight): try the single reader then
    let found = if found.is_empty() {
        rxing::helpers::detect_in_luma_with_hints(luma, pic.w, pic.h, None, &mut hints).map(|r| vec![r]).unwrap_or_default()
    } else {
        found
    };
    let mut out: Vec<(f32, Code)> = vec![];
    for r in found {
        let text = r.getText().trim().to_string();
        if text.is_empty() || out.iter().any(|(_, c)| c.text == text) {
            continue;
        }
        let top = r.getRXingResultPoints().iter().map(|p| p.y).fold(f32::MAX, f32::min);
        out.push((top, Code { text, kind: kind_name(&format!("{:?}", r.getBarcodeFormat())) }));
    }
    out.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    out.into_iter().map(|(_, c)| c).collect()
}

/// What goes to the clipboard: one code = its text, several = one per line
pub fn clip_text(codes: &[Code]) -> String {
    codes.iter().map(|c| c.text.as_str()).collect::<Vec<_>>().join("\n")
}

/// The toast after reading: what was found, short
pub fn toast(codes: &[Code]) -> String {
    match codes {
        [] => "No QR code or barcode found".into(),
        [c] => {
            let mut t: String = c.text.chars().take(60).collect();
            if c.text.chars().count() > 60 {
                t.push('…');
            }
            format!("{} copied: {t}", c.kind)
        }
        _ => format!("Copied {} codes, one per line", codes.len()),
    }
}

fn luma(pic: &Pic) -> Vec<u8> {
    pic.px
        .chunks_exact(4)
        .map(|p| {
            // premultiplied: a see-through pixel counts as white paper, not as black
            let a = p[3] as u32;
            let l = (p[0] as u32 * 299 + p[1] as u32 * 587 + p[2] as u32 * 114) / 1000;
            (l + 255 - a).min(255) as u8
        })
        .collect()
}

fn kind_name(debug: &str) -> String {
    match debug {
        "QR_CODE" => "QR code".into(),
        "MICRO_QR_CODE" | "RECTANGULAR_MICRO_QR_CODE" => "Micro QR code".into(),
        "DATA_MATRIX" => "Data Matrix".into(),
        "PDF_417" => "PDF417".into(),
        "AZTEC" => "Aztec code".into(),
        "EAN_13" => "EAN-13".into(),
        "EAN_8" => "EAN-8".into(),
        "UPC_A" => "UPC-A".into(),
        "UPC_E" => "UPC-E".into(),
        "CODE_128" => "Code 128".into(),
        "CODE_39" => "Code 39".into(),
        "CODE_93" => "Code 93".into(),
        _ => "Barcode".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rxing::Writer;

    /// A picture with the code drawn at `scale` px a module, a white margin around it, on a w x h page
    fn picture(text: &str, format: rxing::BarcodeFormat, w: u32, h: u32, at: (u32, u32), dark_page: bool) -> Pic {
        let m = rxing::MultiFormatWriter.encode(text, &format, 0, 0).expect("encode");
        let (mw, mh) = (m.getWidth(), m.getHeight());
        let scale = if format == rxing::BarcodeFormat::QR_CODE { 6 } else { 3 };
        let mut p = Pic::new(w, h);
        let page = if dark_page { 20 } else { 255 };
        for px in p.px.chunks_exact_mut(4) {
            px.copy_from_slice(&[page, page, page, 255]);
        }
        let bar_h = if format == rxing::BarcodeFormat::QR_CODE { mh * scale } else { 80 };
        for y in 0..bar_h + 40 {
            for x in 0..mw * scale + 40 {
                let (px, py) = (at.0 + x, at.1 + y);
                let inside = x >= 20 && y >= 20 && x < mw * scale + 20 && y < bar_h + 20;
                let dark = inside && m.get((x - 20) / scale, if mh == 1 { 0 } else { ((y - 20) / scale).min(mh - 1) });
                // a light code on a dark page (a dark-mode website): light modules, dark gaps
                let v = if dark_page { if dark { 230 } else { 20 } } else if dark { 0 } else { 255 };
                let i = ((py * w + px) * 4) as usize;
                p.px[i..i + 4].copy_from_slice(&[v, v, v, 255]);
            }
        }
        p
    }

    #[test]
    fn reads_a_qr_code_and_a_barcode() {
        let p = picture("https://sonela.app/lasso", rxing::BarcodeFormat::QR_CODE, 400, 300, (60, 40), false);
        let codes = read(&p);
        assert_eq!(codes, vec![Code { text: "https://sonela.app/lasso".into(), kind: "QR code".into() }]);
        assert_eq!(toast(&codes), "QR code copied: https://sonela.app/lasso");

        let p = picture("5901234123457", rxing::BarcodeFormat::EAN_13, 500, 200, (30, 30), false);
        let codes = read(&p);
        assert_eq!(codes.len(), 1);
        assert_eq!(codes[0].text, "5901234123457");
        assert_eq!(codes[0].kind, "EAN-13");
    }

    #[test]
    fn a_light_code_on_a_dark_page() {
        let p = picture("hello from a dark page", rxing::BarcodeFormat::QR_CODE, 400, 320, (50, 50), true);
        assert_eq!(read(&p).first().map(|c| c.text.as_str()), Some("hello from a dark page"));
    }

    #[test]
    fn nothing_found_and_odd_input() {
        let mut p = Pic::new(300, 200);
        for px in p.px.chunks_exact_mut(4) {
            px.copy_from_slice(&[255, 255, 255, 255]);
        }
        assert!(read(&p).is_empty());
        assert!(read(&Pic::new(3, 3)).is_empty());
        assert_eq!(toast(&[]), "No QR code or barcode found");
        let two = vec![Code { text: "a".into(), kind: "QR code".into() }, Code { text: "b".into(), kind: "QR code".into() }];
        assert_eq!(clip_text(&two), "a\nb");
        assert_eq!(toast(&two), "Copied 2 codes, one per line");
    }
}
