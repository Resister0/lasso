//! Freehand (the 4th mode next to Area / Window / Screen): drag any outline round what you want. The box becomes the
//! outline's bounds and the outline is kept relative to the box (0..1), so moving or resizing the box takes it along.
//! Outside the outline the saved PNG is see-through (JPEG: white) and the frozen screen is dimmed there.

use crate::shapes::{Pic, R};
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

/// Points closer than this (picture px) to the last one are dropped while drawing
pub const STEP: f32 = 2.0;

/// The outline in picture px -> relative to the box (0..1)
pub fn to_box(pts: &[(f32, f32)], b: &R) -> Vec<(f32, f32)> {
    let (w, h) = (b.w.max(1.0), b.h.max(1.0));
    pts.iter().map(|p| (((p.0 - b.x) / w).clamp(0.0, 1.0), ((p.1 - b.y) / h).clamp(0.0, 1.0))).collect()
}

/// Relative outline -> picture px in the box `b`
pub fn in_box(rel: &[(f32, f32)], b: &R) -> Vec<(f32, f32)> {
    rel.iter().map(|p| (b.x + p.0 * b.w, b.y + p.1 * b.h)).collect()
}

/// The bounds of the points
pub fn bounds(pts: &[(f32, f32)]) -> Option<R> {
    let first = pts.first()?;
    let (mut x0, mut y0, mut x1, mut y1) = (first.0, first.1, first.0, first.1);
    for p in pts {
        x0 = x0.min(p.0);
        y0 = y0.min(p.1);
        x1 = x1.max(p.0);
        y1 = y1.max(p.1);
    }
    Some(R::new(x0, y0, x1 - x0, y1 - y0))
}

/// Is the drawn outline worth keeping (not a click, not a line)?
pub fn usable(pts: &[(f32, f32)], min: f32) -> bool {
    pts.len() >= 3 && bounds(pts).is_some_and(|b| b.w >= min && b.h >= min)
}

/// Everything outside the outline becomes see-through. `rel` = relative to the picture (the box), `pic` premultiplied.
pub fn cut(pic: &mut Pic, rel: &[(f32, f32)]) {
    let Some(mask) = mask(pic.w, pic.h, rel) else { return };
    for (px, m) in pic.px.chunks_exact_mut(4).zip(mask.data()) {
        if *m == 255 {
            continue;
        }
        let m = *m as u32;
        for c in px.iter_mut() {
            *c = ((*c as u32 * m + 127) / 255) as u8;
        }
    }
}

/// 255 inside the outline, 0 outside, soft on the edge
fn mask(w: u32, h: u32, rel: &[(f32, f32)]) -> Option<tiny_skia::Mask> {
    if rel.len() < 3 {
        return None;
    }
    let mut m = tiny_skia::Mask::new(w, h)?;
    let mut pb = tiny_skia::PathBuilder::new();
    for (i, p) in rel.iter().enumerate() {
        let (x, y) = (p.0 * w as f32, p.1 * h as f32);
        if i == 0 {
            pb.move_to(x, y);
        } else {
            pb.line_to(x, y);
        }
    }
    pb.close();
    m.fill_path(&pb.finish()?, tiny_skia::FillRule::Winding, true, tiny_skia::Transform::identity());
    Some(m)
}

/// An SVG path ("M x y L x y ... Z") of screen points for the overlay's Path
pub fn path_cmds(pts: &[(f32, f32)], close: bool) -> String {
    let mut s = String::with_capacity(pts.len() * 14);
    for (i, p) in pts.iter().enumerate() {
        s.push_str(if i == 0 { "M " } else { " L " });
        s.push_str(&format!("{:.1} {:.1}", p.0, p.1));
    }
    if close && pts.len() > 2 {
        s.push_str(" Z");
    }
    s
}

/// The dim between the box and the outline, as a picture to lay over the box (its points 0..1 of the box, its size in screen
/// px). A picture and not a Path: the software renderer draws a whole Path again when a redraw touches any part of it, so a
/// see-through one got darker each time. A big box gets a smaller picture; the edge lies under the outline's line.
pub fn dim_pic(rel: &[(f32, f32)], w: f32, h: f32) -> Image {
    type Last = Option<(Vec<(f32, f32)>, u32, u32, Image)>;
    thread_local!(static LAST: std::cell::RefCell<Last> = const { std::cell::RefCell::new(None) });
    let k = (900.0 / w.max(h)).min(1.0);
    let (pw, ph) = (((w * k) as u32).max(1), ((h * k) as u32).max(1));
    LAST.with(|l| {
        let mut l = l.borrow_mut();
        if let Some((r, a, b, i)) = l.as_ref() {
            if r == rel && (*a, *b) == (pw, ph) {
                return i.clone();
            }
        }
        let mut buf = SharedPixelBuffer::<Rgba8Pixel>::new(pw, ph);
        if let Some(m) = mask(pw, ph, rel) {
            for (px, m) in buf.make_mut_slice().iter_mut().zip(m.data()) {
                px.a = ((255 - *m as u32) * DIM / 255) as u8;
            }
        }
        let i = Image::from_rgba8_premultiplied(buf);
        *l = Some((rel.to_vec(), pw, ph, i.clone()));
        i
    })
}

/// how dark it is round the box (#0000007a, the same as in overlay.slint)
const DIM: u32 = 0x7a;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outline_follows_the_box() {
        let b = R::new(100.0, 50.0, 200.0, 100.0);
        let pts = vec![(100.0, 50.0), (300.0, 50.0), (200.0, 150.0)];
        let rel = to_box(&pts, &b);
        assert_eq!(rel, vec![(0.0, 0.0), (1.0, 0.0), (0.5, 1.0)]);
        // the box moved and grew: the outline comes along
        assert_eq!(in_box(&rel, &R::new(0.0, 0.0, 400.0, 200.0)), vec![(0.0, 0.0), (400.0, 0.0), (200.0, 200.0)]);
        assert_eq!(bounds(&pts), Some(R::new(100.0, 50.0, 200.0, 100.0)));
        assert!(usable(&pts, 4.0));
        // a click or a straight stroke is no outline
        assert!(!usable(&[(1.0, 1.0), (2.0, 2.0)], 4.0));
        assert!(!usable(&[(0.0, 0.0), (50.0, 1.0), (100.0, 0.0)], 4.0));
    }

    #[test]
    fn outside_the_outline_is_see_through() {
        let mut p = Pic::new(40, 40);
        p.px.chunks_exact_mut(4).for_each(|px| px.copy_from_slice(&[200, 100, 50, 255]));
        // a triangle: top-left, top-right, bottom-left
        cut(&mut p, &[(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)]);
        assert_eq!(p.at(5, 5), [200, 100, 50, 255]);
        assert_eq!(p.at(35, 35)[3], 0);
        assert_eq!(p.at(35, 35), [0, 0, 0, 0]);
        // too few points: the picture stays whole
        let mut q = Pic::new(10, 10);
        q.px.fill(255);
        cut(&mut q, &[(0.0, 0.0), (1.0, 1.0)]);
        assert!(q.px.iter().all(|v| *v == 255));
    }

    #[test]
    fn svg_path() {
        assert_eq!(path_cmds(&[(1.0, 2.0), (3.5, 4.3), (5.0, 6.0)], true), "M 1.0 2.0 L 3.5 4.3 L 5.0 6.0 Z");
        assert_eq!(path_cmds(&[(1.0, 2.0), (3.0, 4.0)], true), "M 1.0 2.0 L 3.0 4.0");
        assert_eq!(path_cmds(&[], true), "");
    }

    #[test]
    fn the_dim_leaves_the_shape_bright() {
        let at = |rel: &[(f32, f32)], w: f32, h: f32, x: f32, y: f32| {
            let b = dim_pic(rel, w, h).to_rgba8_premultiplied().unwrap();
            assert!(b.width() <= 900 && b.height() <= 900, "a big box gets a smaller picture");
            b.as_slice()[(y * b.height() as f32) as usize * b.width() as usize + (x * b.width() as f32) as usize]
        };
        let cw = [(0.2, 0.2), (0.8, 0.2), (0.8, 0.8), (0.2, 0.8)];
        let mut ccw = cw;
        ccw.reverse();
        // whichever way it was drawn
        for rel in [&cw, &ccw] {
            assert_eq!(at(rel, 100.0, 50.0, 0.5, 0.5).a, 0);
            assert_eq!(at(rel, 100.0, 50.0, 0.1, 0.5), Rgba8Pixel { r: 0, g: 0, b: 0, a: 0x7a });
        }
        assert_eq!(at(&cw, 2560.0, 1440.0, 0.5, 0.05).a, 0x7a);
    }
}
