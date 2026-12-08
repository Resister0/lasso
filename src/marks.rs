//! Three of the drawing tools: the ruler (a line that says how long it is), the magnifier (a round bubble with the
//! spot under it zoomed in) and emoji stamps. Drawn by shapes.rs through these, so the screen and the saved picture
//! are the same.
//!
//! The emoji are Noto Color Emoji (SIL Open Font License, assets/emoji/OFL.txt) rendered once to 128 px PNGs.

use crate::shapes::{draw_text, text_metrics, Doc, Pic, Shape, IR, R};
use std::sync::OnceLock;
use tiny_skia::{FillRule, LineCap, Paint, PathBuilder, PixmapMut, PixmapPaint, Stroke, Transform};

/// The emoji you can stamp, in the order the options bar shows them: (id, file)
pub const EMOJI: [(&str, &[u8]); 20] = [
    ("grin", include_bytes!("../assets/emoji/grin.png")),
    ("joy", include_bytes!("../assets/emoji/joy.png")),
    ("love", include_bytes!("../assets/emoji/love.png")),
    ("think", include_bytes!("../assets/emoji/think.png")),
    ("wow", include_bytes!("../assets/emoji/wow.png")),
    ("sad", include_bytes!("../assets/emoji/sad.png")),
    ("angry", include_bytes!("../assets/emoji/angry.png")),
    ("cool", include_bytes!("../assets/emoji/cool.png")),
    ("up", include_bytes!("../assets/emoji/up.png")),
    ("down", include_bytes!("../assets/emoji/down.png")),
    ("clap", include_bytes!("../assets/emoji/clap.png")),
    ("eyes", include_bytes!("../assets/emoji/eyes.png")),
    ("fire", include_bytes!("../assets/emoji/fire.png")),
    ("heart", include_bytes!("../assets/emoji/heart.png")),
    ("check", include_bytes!("../assets/emoji/check.png")),
    ("cross", include_bytes!("../assets/emoji/cross.png")),
    ("warn", include_bytes!("../assets/emoji/warn.png")),
    ("hundred", include_bytes!("../assets/emoji/hundred.png")),
    ("party", include_bytes!("../assets/emoji/party.png")),
    ("star", include_bytes!("../assets/emoji/star.png")),
];

/// One emoji as a picture (premultiplied, 128 x 128), decoded once
pub fn emoji_pic(id: &str) -> Option<&'static Pic> {
    static ALL: OnceLock<Vec<Pic>> = OnceLock::new();
    let all = ALL.get_or_init(|| EMOJI.iter().map(|(_, b)| decode(b)).collect());
    EMOJI.iter().position(|(k, _)| *k == id).map(|i| &all[i])
}

fn decode(png: &[u8]) -> Pic {
    let Ok(img) = image::load_from_memory_with_format(png, image::ImageFormat::Png) else { return Pic::new(1, 1) };
    let img = img.to_rgba8();
    let (w, h) = img.dimensions();
    let mut px = img.into_raw();
    for p in px.chunks_exact_mut(4) {
        let a = p[3] as u32;
        for c in &mut p[..3] {
            *c = ((*c as u32 * a + 127) / 255) as u8;
        }
    }
    Pic { w, h, px }
}

// ---------------------------------------------------------------------------------------------------------------
// Ruler

/// "219 px · 216 × 37 · 9.7°": length, width x height, angle from level (0-90°). Picture pixels.
pub fn measure_label(a: (f32, f32), b: (f32, f32)) -> String {
    let (dx, dy) = ((b.0 - a.0).abs(), (b.1 - a.1).abs());
    let len = (dx * dx + dy * dy).sqrt();
    let deg = dy.atan2(dx).to_degrees();
    let ang = if deg.fract().abs() < 0.05 || (deg - deg.round()).abs() < 0.05 { format!("{}°", deg.round() as i32) } else { format!("{deg:.1}°") };
    format!("{} px · {} × {} · {ang}", len.round() as i32, dx.round() as i32, dy.round() as i32)
}

fn label_px(size: f32) -> f32 {
    (11.0 + size * 2.0).clamp(13.0, 30.0)
}

/// Where the label chip goes: next to the middle of the line, on the side away from the line, never over it
fn label_rect(a: (f32, f32), b: (f32, f32), size: f32) -> R {
    let px = label_px(size);
    let (tw, th, _, _) = text_metrics(&measure_label(a, b), px, true, false);
    let (w, h) = (tw + px * 1.1, th + px * 0.5);
    let mid = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = (dx * dx + dy * dy).sqrt().max(0.001);
    // a long line: the chip sits on its middle, the line shows on both sides; off to the side it hung over other
    // things on a slanted line (it has to go far out to clear it)
    let along = w / 2.0 * (dx / len).abs() + h / 2.0 * (dy / len).abs();
    if len / 2.0 - along >= tick_len(size) + px {
        return R::new(mid.0 - w / 2.0, mid.1 - h / 2.0, w, h);
    }
    // the normal pointing up (or right for an upright line), then far enough out that the chip's corner clears the line
    let (mut nx, mut ny) = (dy / len, -dx / len);
    if ny > 0.0 || (ny == 0.0 && nx < 0.0) {
        nx = -nx;
        ny = -ny;
    }
    let reach = (w / 2.0 * nx.abs() + h / 2.0 * ny.abs()) + size + px * 0.5;
    R::new(mid.0 + nx * reach - w / 2.0, mid.1 + ny * reach - h / 2.0, w, h)
}

pub fn measure_bbox(a: (f32, f32), b: (f32, f32), size: f32) -> R {
    let tick = tick_len(size);
    R::from_pts(a, b).inflate(tick + size).union(&label_rect(a, b, size).inflate(2.0))
}

pub fn measure_hit(a: (f32, f32), b: (f32, f32), size: f32, p: (f32, f32), tol: f32) -> bool {
    seg_dist(p, a, b) <= size / 2.0 + tol + 2.0 || label_rect(a, b, size).inflate(tol).contains(p)
}

fn tick_len(size: f32) -> f32 {
    size * 2.5 + 6.0
}

pub fn draw_measure(out: &mut PixmapMut, clip: IR, tf: Transform, s: &Shape, a: (f32, f32), b: (f32, f32)) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = (dx * dx + dy * dy).sqrt();
    let mut pb = PathBuilder::new();
    pb.move_to(a.0, a.1);
    pb.line_to(b.0, b.1);
    // a short bar across each end, like a ruler's marks
    if len > 0.5 {
        let (nx, ny) = (-dy / len * tick_len(s.size) / 2.0, dx / len * tick_len(s.size) / 2.0);
        for e in [a, b] {
            pb.move_to(e.0 - nx, e.1 - ny);
            pb.line_to(e.0 + nx, e.1 + ny);
        }
    }
    let st = Stroke { width: s.size, line_cap: LineCap::Round, ..Stroke::default() };
    if let Some(p) = pb.finish() {
        // a thin dark edge first, so a white or yellow ruler still shows on a light page
        let edge = Stroke { width: s.size + 2.0, line_cap: LineCap::Round, ..Stroke::default() };
        out.stroke_path(&p, &paint([0, 0, 0, 255], 0.35), &edge, tf, None);
        out.stroke_path(&p, &paint(s.color, 1.0), &st, tf, None);
    }
    // the chip: dark, rounded, white text
    let r = label_rect(a, b, s.size);
    let px = label_px(s.size);
    if let Some(chip) = round_rect(&r, r.h / 2.0) {
        out.fill_path(&chip, &paint([18, 18, 22, 255], 0.94), FillRule::Winding, tf, None);
    }
    let text = measure_label(a, b);
    let (tw, th, _, _) = text_metrics(&text, px, true, false);
    draw_text(out, clip, (r.x + (r.w - tw) / 2.0, r.y + (r.h - th) / 2.0), &text, px, true, false, [255, 255, 255, 255]);
}

// ---------------------------------------------------------------------------------------------------------------
// Magnifier

/// The zoom of a magnifier: its size slider (1.5x to 4x)
pub fn zoom_of(s: &Shape) -> f32 {
    s.size.clamp(1.5, 4.0)
}

/// The bubble: the spot under its middle, zoomed, inside a ring in the shape's colour. A 1 x 1 picture = the
/// shadow pass (shapes.rs draws the shape in black to blur it): then only the round shape.
pub fn draw_magnify(doc: &Doc, out: &mut PixmapMut, tf: Transform, s: &Shape, r: &R) {
    let d = r.w.min(r.h);
    if d < 2.0 {
        return;
    }
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let Some(circle) = PathBuilder::from_circle(cx, cy, d / 2.0) else { return };
    if doc.base.w <= 1 {
        out.fill_path(&circle, &paint(s.color, 1.0), FillRule::Winding, tf, None);
        return;
    }
    let base = &doc.base;
    if let Some(src) = tiny_skia::PixmapRef::from_bytes(&base.px, base.w, base.h) {
        let z = zoom_of(s);
        // picture point (cx, cy) stays where it is, everything around it grows z times
        let t = Transform::from_translate(cx, cy).pre_scale(z, z).pre_translate(-cx, -cy);
        let pattern = tiny_skia::Pattern::new(src, tiny_skia::SpreadMode::Pad, tiny_skia::FilterQuality::Bicubic, 1.0, t);
        let pp = Paint { shader: pattern, anti_alias: true, ..Paint::default() };
        out.fill_path(&circle, &pp, FillRule::Winding, tf, None);
    }
    let ring = (d / 40.0).clamp(2.0, 6.0);
    out.stroke_path(&circle, &paint(s.color, 1.0), &Stroke { width: ring, ..Stroke::default() }, tf, None);
}

// ---------------------------------------------------------------------------------------------------------------
// Emoji

pub fn draw_emoji(out: &mut PixmapMut, tf: Transform, r: &R, id: &str) {
    let Some(pic) = emoji_pic(id) else { return };
    let Some(src) = tiny_skia::PixmapRef::from_bytes(&pic.px, pic.w, pic.h) else { return };
    let t = tf.pre_translate(r.x, r.y).pre_scale(r.w / pic.w as f32, r.h / pic.h as f32);
    let pp = PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..PixmapPaint::default() };
    out.draw_pixmap(0, 0, src, &pp, t, None);
}

// ---------------------------------------------------------------------------------------------------------------

fn paint(c: [u8; 4], opacity: f32) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(c[0], c[1], c[2], (c[3] as f32 * opacity) as u8);
    p.anti_alias = true;
    p
}

fn round_rect(r: &R, rad: f32) -> Option<tiny_skia::Path> {
    let rad = rad.min(r.w / 2.0).min(r.h / 2.0);
    let (x0, y0, x1, y1) = (r.x, r.y, r.x + r.w, r.y + r.h);
    let k = 0.5523 * rad;
    let mut pb = PathBuilder::new();
    pb.move_to(x0 + rad, y0);
    pb.line_to(x1 - rad, y0);
    pb.cubic_to(x1 - rad + k, y0, x1, y0 + rad - k, x1, y0 + rad);
    pb.line_to(x1, y1 - rad);
    pb.cubic_to(x1, y1 - rad + k, x1 - rad + k, y1, x1 - rad, y1);
    pb.line_to(x0 + rad, y1);
    pb.cubic_to(x0 + rad - k, y1, x0, y1 - rad + k, x0, y1 - rad);
    pb.line_to(x0, y0 + rad);
    pb.cubic_to(x0, y0 + rad - k, x0 + rad - k, y0, x0 + rad, y0);
    pb.close();
    pb.finish()
}

fn seg_dist(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (vx, vy) = (b.0 - a.0, b.1 - a.1);
    let l2 = vx * vx + vy * vy;
    let t = if l2 > 0.0 { (((p.0 - a.0) * vx + (p.1 - a.1) * vy) / l2).clamp(0.0, 1.0) } else { 0.0 };
    let (qx, qy) = (a.0 + t * vx, a.1 + t * vy);
    ((p.0 - qx).powi(2) + (p.1 - qy).powi(2)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ruler_label() {
        assert_eq!(measure_label((0.0, 0.0), (216.0, 37.0)), "219 px · 216 × 37 · 9.7°");
        assert_eq!(measure_label((10.0, 10.0), (110.0, 10.0)), "100 px · 100 × 0 · 0°");
        assert_eq!(measure_label((50.0, 80.0), (50.0, 20.0)), "60 px · 0 × 60 · 90°");
        assert_eq!(measure_label((0.0, 0.0), (30.0, -30.0)), "42 px · 30 × 30 · 45°");
    }

    #[test]
    fn ruler_label_place() {
        // a long line: the chip on its middle, the line shows on both sides of it
        for (a, b) in [((0.0, 100.0), (300.0, 100.0)), ((100.0, 0.0), (100.0, 300.0)), ((0.0, 0.0), (400.0, 300.0)), ((400.0, 0.0), (0.0, 300.0))] {
            let r = label_rect(a, b, 2.0);
            let mid = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
            assert!(((r.x + r.w / 2.0) - mid.0).abs() < 0.01 && ((r.y + r.h / 2.0) - mid.1).abs() < 0.01, "{a:?}-{b:?}");
            assert!(!r.contains(a) && !r.contains(b));
            assert!(!r.contains((a.0 + (b.0 - a.0) * 0.1, a.1 + (b.1 - a.1) * 0.1)));
            assert!(measure_bbox(a, b, 2.0).contains((r.x + 1.0, r.y + 1.0)));
            assert!(measure_hit(a, b, 2.0, (r.x + r.w / 2.0, r.y + r.h / 2.0), 1.0));
        }
        // a short line: the chip goes off to the side (above a level one) and covers none of it
        for (a, b) in [((0.0, 100.0), (60.0, 100.0)), ((0.0, 0.0), (40.0, 30.0)), ((100.0, 0.0), (100.0, 50.0))] {
            let r = label_rect(a, b, 2.0);
            for i in 0..=50 {
                let t = i as f32 / 50.0;
                let p = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
                assert!(!r.contains(p), "{a:?}-{b:?}: chip {r:?} covers {p:?}");
            }
        }
        let r = label_rect((0.0, 100.0), (60.0, 100.0), 2.0);
        assert!(r.y + r.h < 100.0);
    }

    #[test]
    fn every_emoji_loads() {
        for (id, _) in EMOJI {
            let p = emoji_pic(id).expect(id);
            assert_eq!((p.w, p.h), (128, 128), "{id}");
            // not empty: the middle of each picture has colour
            assert!(p.px.chunks_exact(4).filter(|c| c[3] > 200).count() > 2000, "{id}");
        }
        assert!(emoji_pic("nope").is_none());
    }
}
