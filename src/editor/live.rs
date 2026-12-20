//! A drag draws only what moves: the shapes being drawn, moved or resized become a small picture of their own, the
//! rest of the box is made once when the drag begins. Drawing the whole box again on every move was what made the
//! highlighter, the blur and any shape under another one lag on a big screen.

use super::{Drag, Editor, Kind, IR};
use crate::shapes::{render, render_one, Doc};

/// What moves right now
#[derive(Clone, Debug, PartialEq)]
pub struct Live {
    /// indices in `doc.shapes`, lowest first
    pub idx: Vec<usize>,
    /// one shape on top of everything that doesn't mix with the picture below: see-through around it. Else its picture
    /// holds everything in its area, also the shapes above it.
    pub alone: bool,
}

impl Editor {
    /// None: nothing moves, or it changes the whole box (a spotlight darkens all the rest)
    pub fn live(&self) -> Option<Live> {
        let mut idx = match self.drag.as_ref()? {
            Drag::Draw { idx, .. } | Drag::ResizeShape { idx, .. } => vec![*idx],
            Drag::MoveSel { .. } => self.sel.clone(),
            _ => return None,
        };
        idx.sort_unstable();
        idx.dedup();
        let top = idx.len() == 1 && idx[0] + 1 == self.doc.shapes.len();
        let mut mixes = false;
        for &i in &idx {
            match self.doc.shapes.get(i)?.kind {
                Kind::Spotlight { .. } => return None,
                Kind::Highlight { .. } | Kind::Blur { .. } => mixes = true,
                _ => {}
            }
        }
        (!idx.is_empty()).then_some(Live { idx, alone: top && !mixes })
    }

    /// The part of the box `b` the moving shapes cover now (picture px)
    pub fn live_area(&self, l: &Live, b: &IR) -> Option<IR> {
        let shapes = &self.doc.shapes;
        // the shadow reaches a little over the shape's own bounds
        let reach = if l.alone { 4.0 } else { 10.0 };
        let mut a = l.idx.iter().filter_map(|&i| shapes.get(i)).map(|s| s.bbox().inflate(reach)).reduce(|a, r| a.union(&r))?.ir().intersect(b);
        // a blur looks different when it's cut: one that touches the area comes along whole
        while !l.alone && !a.is_empty() {
            let before = a;
            for s in shapes.iter().filter(|s| matches!(s.kind, Kind::Blur { .. })) {
                let r = s.bbox().ir().intersect(b);
                if !r.is_empty() && !r.intersect(&a).is_empty() {
                    a = a.f().union(&r.f()).ir();
                }
            }
            if a == before {
                break;
            }
        }
        (!a.is_empty()).then_some(a)
    }

    pub fn draw_live(&self, l: &Live, area: IR, out: &mut tiny_skia::PixmapMut) {
        if l.alone {
            render_one(&self.doc, &self.doc.shapes[l.idx[0]], area, out);
        } else {
            render(&self.doc, area, out);
        }
    }

    /// Everything that stays where it is; None = only the bare picture does
    pub fn still(&self, l: &Live) -> Option<Doc> {
        let shapes: Vec<_> = self.doc.shapes.iter().enumerate().filter(|(i, _)| !l.idx.contains(i)).map(|(_, s)| s.clone()).collect();
        (!shapes.is_empty()).then(|| Doc { base: self.doc.base.clone(), shapes, images: self.doc.images.clone() })
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::ed;
    use super::super::{Phase, Tool, R};
    use super::*;
    use crate::shapes::flatten;
    use tiny_skia::{Pixmap, PixmapPaint, Transform};

    /// The screen while dragging: the still shapes with the live picture over them
    fn on_screen(e: &Editor) -> Vec<u8> {
        let b = e.box_ir().unwrap();
        let l = e.live().expect("live");
        let still = e.still(&l).unwrap_or(Doc { base: e.doc.base.clone(), shapes: vec![], images: Default::default() });
        let mut under = Pixmap::new(b.w as u32, b.h as u32).unwrap();
        render(&still, b, &mut under.as_mut());
        let a = e.live_area(&l, &b).unwrap();
        let mut live = Pixmap::new(a.w as u32, a.h as u32).unwrap();
        e.draw_live(&l, a, &mut live.as_mut());
        under.draw_pixmap(a.x - b.x, a.y - b.y, live.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
        under.take()
    }
    fn edit() -> Editor {
        let mut e = ed();
        e.boxr = Some(R::new(10.0, 10.0, 380.0, 280.0));
        e.phase = Phase::Edit;
        e
    }
    fn drag(e: &mut Editor, t: Tool, a: (f32, f32), b: (f32, f32), up: bool) {
        e.set_tool(t);
        e.pointer_down(a.0, a.1, 1);
        e.pointer_move((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        e.pointer_move(b.0, b.1);
        if up {
            e.pointer_up(b.0, b.1);
        }
    }

    /// what shows during a drag is what's there after it, also next to a blur and for a shape lying under another one
    #[test]
    fn a_drag_looks_like_its_result() {
        for t in [Tool::Highlight, Tool::Blur, Tool::Rect, Tool::Arrow, Tool::Pen] {
            let mut e = edit();
            drag(&mut e, Tool::Blur, (60.0, 60.0), (160.0, 130.0), true);
            drag(&mut e, Tool::Rect, (200.0, 100.0), (300.0, 200.0), true);
            drag(&mut e, t, (100.0, 90.0), (260.0, 180.0), false);
            close(&on_screen(&e), &flatten(&e.doc, e.box_ir().unwrap()).px, &format!("drawing {t:?}"));
        }
        let mut e = edit();
        drag(&mut e, Tool::Rect, (60.0, 60.0), (160.0, 130.0), true);
        drag(&mut e, Tool::Blur, (100.0, 100.0), (200.0, 180.0), true);
        drag(&mut e, Tool::Arrow, (80.0, 70.0), (220.0, 190.0), true);
        e.set_tool(Tool::Select);
        e.pointer_down(60.0, 80.0, 1);
        e.pointer_move(75.0, 90.0);
        assert_eq!(e.live(), Some(Live { idx: vec![0], alone: false }));
        close(&on_screen(&e), &flatten(&e.doc, e.box_ir().unwrap()).px, "moving the lowest shape");
    }
    /// The same picture. A curve's edge is 16 samples a pixel, and where the area starts decides how the last one
    /// rounds: a pixel or two may be that one sample off, the rest only by the rounding of the colours.
    fn close(a: &[u8], b: &[u8], what: &str) {
        assert_eq!(a.len(), b.len());
        let off: Vec<_> = a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0.iter()).enumerate().map(|(i, (x, y))| (i, (0..4).map(|c| x[c].abs_diff(y[c])).max().unwrap_or(0))).filter(|(_, d)| *d > 2).collect();
        assert!(off.len() <= 4 && off.iter().all(|(_, d)| *d <= 16), "{what}: {} pixels differ, first {:?}", off.len(), &off[..off.len().min(12)]);
    }

    /// a small shape costs its own size, not the box's
    #[test]
    fn only_the_moving_part() {
        for t in [Tool::Highlight, Tool::Blur, Tool::Ellipse] {
            let mut e = edit();
            drag(&mut e, t, (50.0, 50.0), (90.0, 80.0), false);
            let l = e.live().unwrap();
            let a = e.live_area(&l, &e.box_ir().unwrap()).unwrap();
            assert!(a.w < 100 && a.h < 90, "{t:?}: {a:?}");
        }
    }
}
