//! The colour panel's own part: hue / saturation / value both ways, a typed #hex, the colours the user keeps (config
//! `my_colours` = "ff2d95,7c5cff") and the two pictures of the picker.

use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

pub type Rgb = [u8; 3];

/// two rows of eight in the panel, the last place is the "+"
pub const KEEP: usize = 15;

/// 0..1 each
pub fn to_hsv(c: Rgb) -> [f32; 3] {
    let [r, g, b] = c.map(|v| v as f32 / 255.0);
    let max = r.max(g).max(b);
    let d = max - r.min(g).min(b);
    if d <= 0.0 {
        return [0.0, 0.0, max];
    }
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    [h / 6.0, d / max, max]
}

pub fn from_hsv([h, s, v]: [f32; 3]) -> Rgb {
    let f = |n: f32| {
        let k = (n + h.rem_euclid(1.0) * 6.0) % 6.0;
        ((v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)) * 255.0).round() as u8
    };
    [f(5.0), f(3.0), f(1.0)]
}

/// "#e8433a", "E8433A" or "e43"
pub fn parse_hex(s: &str) -> Option<Rgb> {
    let s = s.trim().trim_start_matches('#');
    if !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let long: String = match s.len() {
        6 => s.to_string(),
        3 => s.chars().flat_map(|c| [c, c]).collect(),
        _ => return None,
    };
    let v = u32::from_str_radix(&long, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

pub fn hex(c: Rgb) -> String {
    format!("{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

/// The kept colours from the config; anything unreadable is left out, no doubles
pub fn kept(cfg: &str) -> Vec<Rgb> {
    let mut v: Vec<Rgb> = vec![];
    for c in cfg.split(',').filter_map(parse_hex) {
        if !v.contains(&c) && v.len() < KEEP {
            v.push(c);
        }
    }
    v
}

pub fn kept_text(v: &[Rgb]) -> String {
    v.iter().map(|c| hex(*c).to_lowercase()).collect::<Vec<_>>().join(",")
}

/// How much of the pixel lies inside a rectangle with round corners
fn round_edge(x: u32, y: u32, w: u32, h: u32, r: f32) -> f32 {
    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
    let dx = (r - px).max(px - (w as f32 - r)).max(0.0);
    let dy = (r - py).max(py - (h as f32 - r)).max(0.0);
    (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0)
}

fn picture(w: u32, h: u32, r: f32, at: impl Fn(f32, f32) -> Rgb) -> Image {
    let (w, h) = (w.max(2), h.max(2));
    let mut b = SharedPixelBuffer::<Rgba8Pixel>::new(w, h);
    for (i, p) in b.make_mut_slice().iter_mut().enumerate() {
        let (x, y) = (i as u32 % w, i as u32 / w);
        let c = at(x as f32 / (w - 1) as f32, y as f32 / (h - 1) as f32);
        *p = Rgba8Pixel { r: c[0], g: c[1], b: c[2], a: (round_edge(x, y, w, h, r) * 255.0) as u8 };
    }
    Image::from_rgba8(b)
}

/// The field: saturation to the right, value upwards
pub fn field(hue: f32, w: u32, h: u32, r: f32) -> Image {
    picture(w, h, r, |x, y| from_hsv([hue, x, 1.0 - y]))
}

pub fn hue_strip(w: u32, h: u32) -> Image {
    picture(w, h, h as f32 / 2.0, |x, _| from_hsv([x, 1.0, 1.0]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsv_there_and_back() {
        assert_eq!(from_hsv([0.0, 1.0, 1.0]), [255, 0, 0]);
        assert_eq!(from_hsv([1.0 / 3.0, 1.0, 1.0]), [0, 255, 0]);
        assert_eq!(from_hsv([2.0 / 3.0, 1.0, 1.0]), [0, 0, 255]);
        assert_eq!(from_hsv([1.0, 1.0, 1.0]), [255, 0, 0], "the strip's right end is red again");
        for c in [[0xef, 0x44, 0x44], [0x14, 0xa3, 0x8b], [0xff, 0x2d, 0x95], [1, 2, 3], [255, 255, 255], [0, 0, 0], [17, 17, 17], [250, 204, 21]] {
            assert_eq!(from_hsv(to_hsv(c)), c);
        }
    }

    #[test]
    fn typed_hex() {
        assert_eq!(parse_hex("#E8433A"), Some([0xe8, 0x43, 0x3a]));
        assert_eq!(parse_hex(" e43 "), Some([0xee, 0x44, 0x33]));
        for bad in ["", "#", "12345", "1234567", "ggg", "é43", "+12345"] {
            assert_eq!(parse_hex(bad), None, "{bad}");
        }
        assert_eq!(hex([0xe8, 0x43, 0x3a]), "E8433A");
    }

    #[test]
    fn kept_colours() {
        let v = kept("ff2d95, junk,7c5cff,ff2d95,");
        assert_eq!(v, vec![[0xff, 0x2d, 0x95], [0x7c, 0x5c, 0xff]]);
        assert_eq!(kept(&kept_text(&v)), v);
        let many: Vec<Rgb> = (0..40).map(|i| [i, 0, 0]).collect();
        assert_eq!(kept(&kept_text(&many)).len(), KEEP);
        assert!(kept("").is_empty());
    }

    #[test]
    fn round_corners() {
        assert_eq!(round_edge(0, 0, 100, 60, 8.0), 0.0);
        assert_eq!(round_edge(50, 0, 100, 60, 8.0), 1.0);
        assert_eq!(round_edge(99, 30, 100, 60, 8.0), 1.0);
    }
}
