//! A press on a text with the Text tool: a click writes in it, a drag moves it. Also while it's being written, the writing goes on after.

use super::{dist, Drag, Editor, Kind};

impl Editor {
    /// the pressed text can be gone by now, or another shape has its number: a key deletes and reorders while the button is held
    fn still_text(&self, i: usize) -> bool {
        matches!(self.doc.shapes.get(i).map(|s| &s.kind), Some(Kind::Text { .. }))
    }

    /// a few px of a shaky hand are still a click
    pub(super) fn drag_text(&mut self, i: usize, start: (f32, f32), p: (f32, f32)) {
        if !self.still_text(i) {
            self.drag = None;
            return;
        }
        if dist(start, p) * self.view.s <= 4.0 * self.ui_scale {
            return;
        }
        // a text being written has its undo step already
        if self.typing != Some(i) {
            self.checkpoint();
        }
        self.sel = vec![i]; // also while writing: Ctrl+D picks the copy
        if let Some(s) = self.doc.shapes.get_mut(i) {
            s.translate(p.0 - start.0, p.1 - start.1);
        }
        self.drag = Some(Drag::MoveSel { last: p, moved: true });
        self.changed();
    }

    pub(super) fn click_text(&mut self, i: usize) {
        if self.typing != Some(i) && self.still_text(i) {
            self.start_typing(i, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::ed;
    use super::super::{Editor, KeyEv, Kind, Tool};

    fn hold(e: &mut Editor) -> (f32, f32) {
        let a = at(e);
        e.pointer_down(a.0 + 4.0, a.1 + 6.0, 1);
        (a.0 + 4.0, a.1 + 6.0)
    }

    fn at(e: &Editor) -> (f32, f32) {
        match &e.doc.shapes[0].kind {
            Kind::Text { at, .. } => *at,
            _ => panic!("text"),
        }
    }
    fn word(e: &Editor) -> String {
        match &e.doc.shapes[0].kind {
            Kind::Text { text, .. } => text.clone(),
            _ => panic!("text"),
        }
    }
    fn typed(c: &str) -> KeyEv {
        KeyEv { key: c.into(), text: c.into(), ..Default::default() }
    }
    /// a box with "Hi" in it, still being written
    fn hi() -> Editor {
        let mut e = ed();
        e.pointer_down(60.0, 60.0, 1);
        e.pointer_move(320.0, 260.0);
        e.pointer_up(320.0, 260.0);
        e.set_tool(Tool::Text);
        e.pointer_down(100.0, 150.0, 1);
        e.pointer_up(100.0, 150.0);
        for c in ["H", "i"] {
            e.key(&typed(c));
        }
        e
    }
    fn pull(e: &mut Editor, by: (f32, f32)) {
        let a = at(e);
        let p = (a.0 + 4.0, a.1 + 6.0);
        e.pointer_down(p.0, p.1, 1);
        e.pointer_move(p.0 + by.0 / 2.0, p.1 + by.1 / 2.0);
        e.pointer_move(p.0 + by.0, p.1 + by.1);
        e.pointer_up(p.0 + by.0, p.1 + by.1);
    }

    #[test]
    fn a_placed_text_moves_with_the_text_tool() {
        let mut e = hi();
        e.key(&KeyEv::named("Escape"));
        assert!(e.typing.is_none());
        let (was, steps) = (at(&e), e.undo.len());
        pull(&mut e, (40.0, 30.0));
        assert_eq!(at(&e), (was.0 + 40.0, was.1 + 30.0));
        assert!(e.typing.is_none(), "moved, not opened");
        assert_eq!((e.undo.len(), e.doc.shapes.len()), (steps + 1, 1));
        e.undo();
        assert_eq!(at(&e), was);
    }

    #[test]
    fn a_text_deleted_under_the_mouse_is_gone() {
        for key in ["Delete", "Ctrl+N"] {
            let mut e = hi();
            e.key(&KeyEv::named("Escape"));
            let p = hold(&mut e);
            if key == "Delete" { e.key(&KeyEv::named("Delete")); } else { e.reset_box(); }
            assert!(e.doc.shapes.is_empty(), "{key}");
            e.pointer_up(p.0, p.1);
            assert!(e.typing.is_none() && e.sel.is_empty(), "{key}");
            // it closed Lasso here
            e.wheel(p.0, p.1, 1.0);
        }
    }

    #[test]
    fn the_text_under_the_mouse_moves_not_its_copy() {
        let mut e = hi();
        e.action("duplicate");
        let copy = e.doc.shapes[1].clone();
        let was = at(&e);
        pull(&mut e, (30.0, 20.0));
        assert_eq!(at(&e), (was.0 + 30.0, was.1 + 20.0));
        assert_eq!(e.doc.shapes[1], copy);
    }

    #[test]
    fn a_double_click_is_one_undo_step() {
        let mut e = hi();
        e.key(&KeyEv::named("Escape"));
        let steps = e.undo.len();
        let p = hold(&mut e);
        e.pointer_up(p.0, p.1);
        e.pointer_down(p.0, p.1, 1);
        e.double_click(p.0, p.1);
        e.pointer_up(p.0, p.1);
        assert_eq!(e.typing, Some(0));
        e.key(&KeyEv::named("Escape"));
        assert_eq!(e.undo.len(), steps);
    }

    #[test]
    fn a_click_still_writes_in_it() {
        let mut e = hi();
        e.key(&KeyEv::named("Escape"));
        let was = at(&e);
        pull(&mut e, (2.0, 1.0));
        assert_eq!((at(&e), e.typing), (was, Some(0)));
    }

    #[test]
    fn moving_while_writing_goes_on_writing() {
        let mut e = hi();
        let was = at(&e);
        pull(&mut e, (30.0, 20.0));
        assert_eq!((at(&e), e.typing), ((was.0 + 30.0, was.1 + 20.0), Some(0)));
        e.key(&typed("!"));
        assert_eq!(word(&e), "Hi!");
        // moving an old text while it's open is a change of its own
        e.key(&KeyEv::named("Escape"));
        let (was, steps) = (at(&e), e.undo.len());
        pull(&mut e, (1.0, 0.0));
        pull(&mut e, (25.0, 0.0));
        e.key(&KeyEv::named("Escape"));
        assert_eq!((at(&e).0, e.undo.len()), (was.0 + 25.0, steps + 1));
        e.undo();
        assert_eq!(at(&e), was);
    }
}
