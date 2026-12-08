//! Free shape (the 4th mode next to Area / Window / Screen): drag any outline round what you want. The box becomes the
//! outline's bounds and the outline is kept relative to the box (0..1), so moving or resizing the box takes it along.
//! Outside the outline the saved PNG is see-through (JPEG: white) and the frozen screen is dimmed there.

use crate::shapes::{Pic, R};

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

/// The dim between the box and the outline: the box clockwise, the outline the other way round, so the outline is a
/// hole whatever fill rule draws it
pub fn dim_cmds(x0: f32, y0: f32, x1: f32, y1: f32, pts: &[(f32, f32)]) -> String {
    let mut o = pts.to_vec();
    if area(&o) > 0.0 {
        o.reverse();
    }
    format!("{} {}", path_cmds(&[(x0, y0), (x1, y0), (x1, y1), (x0, y1)], true), path_cmds(&o, true))
}

/// Twice the signed area (screen y points down: clockwise > 0)
fn area(pts: &[(f32, f32)]) -> f32 {
    (0..pts.len()).map(|i| { let (a, b) = (pts[i], pts[(i + 1) % pts.len()]); a.0 * b.1 - b.0 * a.1 }).sum()
}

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
        // the outline runs against the box whichever way it was drawn
        let cw = [(1.0, 1.0), (2.0, 1.0), (2.0, 2.0)];
        let ccw = [(2.0, 2.0), (2.0, 1.0), (1.0, 1.0)];
        assert_eq!(dim_cmds(0.0, 0.0, 3.0, 3.0, &cw), dim_cmds(0.0, 0.0, 3.0, 3.0, &ccw));
        assert!(dim_cmds(0.0, 0.0, 3.0, 3.0, &cw).ends_with("M 2.0 2.0 L 2.0 1.0 L 1.0 1.0 Z"));
    }
}
