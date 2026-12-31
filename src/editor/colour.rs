//! The drawing colour: which tools and shapes a new one goes to, and the eyedropper.

use super::{Editor, Fx, Tool, PALETTE};

impl Editor {
    /// Drawing tools share the colour (pick red once, every tool draws red), except the highlighter
    fn style_color(&mut self, c: [u8; 4]) {
        let idx = PALETTE.iter().position(|p| *p == c).map(|i| i as i32).unwrap_or(-1);
        let t = self.tool;
        for (k, st) in self.styles.iter_mut() {
            if *k == t || (t != Tool::Highlight && *k != Tool::Highlight && k.has_color()) {
                st.color = c;
                st.color_idx = idx;
            }
        }
    }

    pub fn set_color(&mut self, c: [u8; 4]) {
        self.style_color(c);
        if self.colour_goes_to_sel() {
            self.apply_sel(|s| s.color = c);
        } else {
            self.changed();
        }
    }

    /// A colour still being chosen (a drag in the panel): the whole drag is one undo step
    pub fn tint(&mut self, c: [u8; 4]) {
        self.style_color(c);
        if self.colour_goes_to_sel() {
            let tag = format!("colour{:?}", self.sel);
            self.apply_sel_tagged(Some(tag), |s| s.color = c);
        } else {
            self.changed();
        }
    }

    /// A new colour changes a shape only when you picked it with Select or are typing in it. A shape just drawn
    /// stays selected without showing it, so it kept getting the colour meant for the next one (24 Nov 2026).
    pub fn colour_goes_to_sel(&self) -> bool {
        self.tool == Tool::Select || self.typing.is_some()
    }

    /// The colour panel's eyedropper: the next click takes its colour from the picture, then the tool (and what was
    /// selected) is back
    pub fn start_eyedrop(&mut self) {
        let back = (self.tool, self.sel.clone());
        self.set_tool(Tool::Picker);
        self.pick_back = Some(back);
    }

    /// Back to the tool, with the colour (None = Esc). False when the eyedropper isn't out.
    pub fn end_eyedrop(&mut self, c: Option<[u8; 4]>) -> bool {
        let Some((t, sel)) = self.pick_back.take() else { return false };
        self.tool = t;
        self.sel = sel;
        match c {
            Some(c) => self.set_color(c),
            None => self.changed(),
        }
        true
    }

    /// A press with the Picker tool
    pub(super) fn press_picker(&mut self, p: (f32, f32)) -> Vec<Fx> {
        let c = self.doc.base.at(p.0 as i32, p.1 as i32);
        let c = [c[0], c[1], c[2], 255];
        let hex = crate::colour::text([c[0], c[1], c[2]], self.colour_fmt);
        if self.end_eyedrop(Some(c)) {
            return vec![Fx::Toast(format!("Drawing with {hex}"))];
        }
        self.set_color(c);
        vec![Fx::Clip(hex.clone()), Fx::Toast(format!("Copied {hex} - the drawing tools use it now"))]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::Keymap;
    use crate::shapes::{Pic, R};
    use std::sync::Arc;

    fn ed() -> Editor {
        let mut pic = Pic::new(400, 300);
        pic.px = [10, 200, 30, 255].repeat(400 * 300);
        let mut e = Editor::new(Arc::new(pic), (400.0, 300.0), Keymap::default());
        e.take_box(R::new(50.0, 50.0, 300.0, 200.0));
        e.set_tool(Tool::Arrow);
        e.pointer_down(120.0, 100.0, 1);
        e.pointer_move(160.0, 130.0);
        e.pointer_up(160.0, 130.0);
        e
    }

    #[test]
    fn a_drag_in_the_panel_is_one_undo_step() {
        let mut e = ed();
        let first = e.doc.shapes[0].color;
        e.set_tool(Tool::Select);
        e.sel = vec![0];
        let steps = e.undo.len();
        for i in 0..50 {
            e.tint([i, 0, 0, 255]);
        }
        assert_eq!(e.doc.shapes[0].color, [49, 0, 0, 255]);
        assert_eq!(e.undo.len(), steps + 1);
        e.action("undo");
        assert_eq!(e.doc.shapes[0].color, first);
        // a drawing tool: the next shape's colour, the drawn one stays
        e.set_tool(Tool::Arrow);
        e.tint([1, 2, 3, 255]);
        assert_eq!((e.doc.shapes[0].color, e.style().color, e.style().color_idx), (first, [1, 2, 3, 255], -1));
        e.set_color(PALETTE[4]);
        assert_eq!(e.style().color_idx, 4);
    }

    #[test]
    fn the_eyedropper_goes_back_to_the_tool() {
        let mut e = ed();
        let green = [10, 200, 30, 255];
        e.start_eyedrop();
        assert_eq!(e.tool, Tool::Picker);
        let fx = e.pointer_down(200.0, 150.0, 1);
        assert!(!fx.iter().any(|f| matches!(f, Fx::Clip(_))), "the clipboard keeps what it had");
        e.pointer_up(200.0, 150.0);
        assert_eq!((e.tool, e.style().color), (Tool::Arrow, green));
        // a selected shape gets it, the highlighter keeps its own colour otherwise
        assert_ne!(e.styles[&Tool::Highlight].color, green);
        e.set_tool(Tool::Select);
        e.sel = vec![0];
        e.start_eyedrop();
        e.pointer_down(200.0, 150.0, 1);
        e.pointer_up(200.0, 150.0);
        assert_eq!((e.tool, e.doc.shapes[0].color), (Tool::Select, green));
        // Esc, or another tool by its key: nothing was picked
        e.start_eyedrop();
        assert!(e.end_eyedrop(None));
        assert_eq!((e.tool, e.sel.len()), (Tool::Select, 1));
        e.start_eyedrop();
        e.set_tool(Tool::Pen);
        assert!(!e.end_eyedrop(None));
        assert_eq!(e.tool, Tool::Pen);
        // the Picker tool itself still copies and stays
        e.set_tool(Tool::Picker);
        let fx = e.pointer_down(200.0, 150.0, 1);
        assert!(fx.iter().any(|f| matches!(f, Fx::Clip(_))));
        assert_eq!(e.tool, Tool::Picker);
    }
}
