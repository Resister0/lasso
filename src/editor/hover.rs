//! What is under the mouse: the edges and handles a press grabs, and the pointer shape that says so before the press.

use super::{dist, Drag, Editor, Kind, Mode, Phase, Tool, R};

/// The resize arrow of each handle (tl, t, tr, r, br, b, bl, l)
const ARROWS: [&str; 8] = ["nwse", "ns", "nesw", "ew", "nwse", "ns", "nesw", "ew"];

impl Editor {
    /// The part of the box's frame a press at `p` grabs: the eight handles, else anywhere along an edge. A drawing tool
    /// takes the edge only from outside: a shape can still start right inside it.
    pub(super) fn hit_box(&self, b: &R, p: (f32, f32)) -> Option<u8> {
        if self.tool == Tool::Picker || self.only_box() {
            return None;
        }
        if let Some(h) = self.hit_handle(b, p).or_else(|| self.hit_bracket(b, p)) {
            return Some(h);
        }
        // a shape drawn over the edge is moved, not the edge
        if self.tool == Tool::Select && self.shape_at(p).is_some() {
            return None;
        }
        let out = self.tol();
        let inside = if matches!(self.tool, Tool::Select | Tool::Crop) { (out * 0.6).min(b.w.min(b.h) / 4.0) } else { 0.0 };
        let on = |v: f32, edge: f32, outward: f32| {
            let d = (v - edge) * outward;
            d <= out && d >= -inside
        };
        let (in_x, in_y) = (p.0 >= b.x && p.0 <= b.r(), p.1 >= b.y && p.1 <= b.b());
        match () {
            _ if in_x && on(p.1, b.y, -1.0) => Some(1),
            _ if in_y && on(p.0, b.r(), 1.0) => Some(3),
            _ if in_x && on(p.1, b.b(), 1.0) => Some(5),
            _ if in_y && on(p.0, b.x, -1.0) => Some(7),
            _ => None,
        }
    }

    /// The corner whose bracket is at `p`: its two arms (16 px along the frame, 4 px thick, 3 of them outside) and about 6 px
    /// around them. A drawing tool takes the arms only from outside, like the edges.
    fn hit_bracket(&self, b: &R, p: (f32, f32)) -> Option<u8> {
        let u = self.ui_scale / self.view.s;
        let inside = if matches!(self.tool, Tool::Select | Tool::Crop) { 7.0 * u } else { u };
        let (rx, ry) = ((16.0 * u).min(b.w / 3.0) + 5.0 * u, (16.0 * u).min(b.h / 3.0) + 5.0 * u);
        [(b.x, b.y, 1.0, 1.0, 0), (b.r(), b.y, -1.0, 1.0, 2), (b.r(), b.b(), -1.0, -1.0, 4), (b.x, b.b(), 1.0, -1.0, 6)].into_iter().find_map(|(cx, cy, sx, sy, h)| {
            // from the corner into the box
            let (dx, dy) = ((p.0 - cx) * sx, (p.1 - cy) * sy);
            let on = |along: f32, reach: f32, across: f32| along >= -9.0 * u && along <= reach && across >= -9.0 * u && across <= inside;
            (on(dx, rx, dy) || on(dy, ry, dx)).then_some(h)
        })
    }

    /// The handle of the one selected shape at `p` (0..8 around a frame; 0 = start and 4 = end of a line). Only with
    /// Select: a drawing tool must not grab the last shape's handle when the next one starts right beside it.
    pub(super) fn hit_shape_handle(&self, p: (f32, f32)) -> Option<(usize, u8)> {
        let &[idx] = self.sel.as_slice() else { return None };
        if self.tool != Tool::Select {
            return None;
        }
        let s = self.doc.shapes.get(idx)?;
        if let Some(fr) = s.frame() {
            return self.hit_handle(&fr, p).map(|h| (idx, h));
        }
        let (a, b) = s.ends()?;
        let t = self.tol();
        if dist(a, p) <= t {
            Some((idx, 0))
        } else if dist(b, p) <= t {
            Some((idx, 4))
        } else {
            None
        }
    }

    /// The pointer shape at the mouse. `elsewhere`: this monitor shows no part of the box (a drag there = a new box).
    pub fn pointer_shape(&self, elsewhere: bool) -> &'static str {
        // while dragging it stays what it was when the drag began, also when the mouse runs ahead of an edge
        match &self.drag {
            Some(Drag::ResizeBox { handle, .. }) => return ARROWS[*handle as usize % 8],
            Some(Drag::ResizeShape { idx, handle, .. }) => return self.end_or_arrow(*idx, *handle),
            Some(Drag::MoveBox { .. } | Drag::MoveSel { .. } | Drag::OnText { .. }) => return "move",
            Some(Drag::Pan { .. }) => return "grabbing",
            Some(_) => return "crosshair",
            None => {}
        }
        if self.keys_sheet {
            return "default";
        }
        if self.phase == Phase::Pick || elsewhere {
            return if matches!(self.mode, Mode::Area | Mode::Free) { "crosshair" } else { "pointer" };
        }
        let p = self.mouse;
        let b = self.boxr.unwrap_or_default();
        if let Some(h) = self.hit_box(&b, p) {
            return ARROWS[h as usize % 8];
        }
        if let Some((idx, h)) = self.hit_shape_handle(p) {
            return self.end_or_arrow(idx, h);
        }
        let on_shape = self.tool == Tool::Select && self.shape_at(p).is_some();
        if self.only_box() && !on_shape && (self.tool == Tool::Select || !b.contains(p)) {
            return if self.zoomed_in() { "grab" } else { "default" };
        }
        match self.tool {
            Tool::Picker => "pointer",
            // a drag that starts outside the box makes a new one
            _ if !b.contains(p) => "crosshair",
            Tool::Select => "move",
            // a placed text can be dragged; in the one being written the text pointer stays
            Tool::Text => match self.shape_at(p) {
                Some(i) if self.typing != Some(i) && matches!(self.doc.shapes[i].kind, Kind::Text { .. }) => "move",
                _ => "text",
            },
            Tool::Step | Tool::Emoji => "pointer",
            _ => "crosshair",
        }
    }

    /// The end of a line or an arrow goes anywhere: a hand. A frame's handle goes one way: its arrow.
    fn end_or_arrow(&self, idx: usize, h: u8) -> &'static str {
        match self.doc.shapes.get(idx).map(|s| &s.kind) {
            Some(Kind::Line { .. } | Kind::Arrow { .. } | Kind::Measure { .. }) => "pointer",
            _ => ARROWS[h as usize % 8],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::ed;
    use super::*;

    fn boxed(tool: Tool) -> Editor {
        let mut e = ed();
        e.pointer_down(100.0, 100.0, 1);
        e.pointer_move(300.0, 250.0);
        e.pointer_up(300.0, 250.0);
        e.set_tool(tool);
        e
    }
    fn at(e: &mut Editor, x: f32, y: f32) -> &'static str {
        e.pointer_move(x, y);
        e.pointer_shape(false)
    }

    /// the whole edge shows its arrow and can be dragged, not only the eight handles
    #[test]
    fn box_edge_is_grabbed_anywhere() {
        let mut e = boxed(Tool::Select);
        for (x, y, want) in [(150.0, 98.0, "ns"), (150.0, 252.0, "ns"), (97.0, 140.0, "ew"), (303.0, 140.0, "ew"), (100.0, 100.0, "nwse"), (300.0, 100.0, "nesw"), (200.0, 150.0, "move"), (350.0, 350.0, "crosshair")] {
            assert_eq!(at(&mut e, x, y), want, "at {x}, {y}");
        }
        e.pointer_down(302.0, 140.0, 1);
        e.pointer_move(342.0, 200.0);
        assert_eq!(e.pointer_shape(false), "ew");
        e.pointer_up(342.0, 200.0);
        assert_eq!(e.boxr, Some(R::new(100.0, 100.0, 240.0, 150.0)));
    }

    /// the whole bracket is the corner, and a few pixels beside it, but not further
    #[test]
    fn corner_brackets_are_grabbed_beside_them_too() {
        let mut e = boxed(Tool::Select);
        for (x, y, want) in [(118.0, 98.0, "nwse"), (98.0, 118.0, "nwse"), (92.0, 92.0, "nwse"), (106.0, 106.0, "nwse"), (283.0, 95.0, "nesw"), (306.0, 235.0, "nwse"), (92.0, 252.0, "nesw"), (125.0, 98.0, "ns"), (88.0, 88.0, "crosshair"), (115.0, 115.0, "move")] {
            assert_eq!(at(&mut e, x, y), want, "at {x}, {y}");
        }
        e.pointer_down(116.0, 96.0, 1);
        e.pointer_move(126.0, 116.0);
        e.pointer_up(126.0, 116.0);
        assert_eq!(e.boxr, Some(R::new(110.0, 120.0, 190.0, 130.0)));
        // a drawing tool starts right beside the arm, inside the box
        let mut e = boxed(Tool::Rect);
        assert_eq!(at(&mut e, 112.0, 103.0), "crosshair");
        assert_eq!(at(&mut e, 112.0, 95.0), "nwse");
    }

    /// a drawing tool still draws from right inside the edge
    #[test]
    fn drawing_starts_at_the_edge() {
        let mut e = boxed(Tool::Rect);
        assert_eq!(at(&mut e, 101.0, 140.0), "crosshair");
        e.pointer_down(101.0, 140.0, 1);
        e.pointer_move(180.0, 200.0);
        e.pointer_up(180.0, 200.0);
        assert_eq!(e.boxr, Some(R::new(100.0, 100.0, 200.0, 150.0)));
        assert_eq!(e.doc.shapes.len(), 1);
    }

    /// a drawn shape's handles show their arrows, a line's ends the hand, the shape itself that it moves
    #[test]
    fn shape_handles_show() {
        let mut e = boxed(Tool::Rect);
        e.pointer_down(140.0, 140.0, 1);
        e.pointer_move(240.0, 210.0);
        e.pointer_up(240.0, 210.0);
        e.set_tool(Tool::Select);
        e.sel = vec![0];
        assert_eq!(at(&mut e, 140.0, 140.0), "nwse");
        assert_eq!(at(&mut e, 240.0, 175.0), "ew");
        assert_eq!(at(&mut e, 165.0, 140.0), "move");
        e.set_tool(Tool::Arrow);
        e.pointer_down(150.0, 225.0, 1);
        e.pointer_move(260.0, 235.0);
        e.pointer_up(260.0, 235.0);
        e.set_tool(Tool::Select);
        e.sel = vec![1];
        assert_eq!(at(&mut e, 260.0, 235.0), "pointer");
    }
}
