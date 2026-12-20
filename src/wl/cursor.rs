//! The mouse pointer's shape over Lasso's own surfaces. Slint asks the window for it (`mouse-cursor` on a TouchArea),
//! which only its own window kinds answer: without this every button on KDE / wlroots showed the plain arrow.

use super::{with_inner, CShape, LWin};
use i_slint_core::cursor::MouseCursorInner;
use i_slint_core::items::BuiltInMouseCursor as B;

impl i_slint_core::window::WindowAdapterInternal for LWin {
    fn set_mouse_cursor(&self, cursor: MouseCursorInner) {
        if let MouseCursorInner::BuiltIn(c) = cursor {
            put(self.id, shape_of(c));
        }
    }
}

fn shape_of(c: B) -> CShape {
    match c {
        B::Pointer => CShape::Pointer,
        B::Move => CShape::Move,
        B::Text => CShape::Text,
        B::Crosshair => CShape::Crosshair,
        B::Grab => CShape::Grab,
        B::Grabbing => CShape::Grabbing,
        B::NsResize | B::NResize | B::SResize => CShape::NsResize,
        B::EwResize | B::EResize | B::WResize => CShape::EwResize,
        B::NwseResize | B::NwResize | B::SeResize => CShape::NwseResize,
        B::NeswResize | B::NeResize | B::SwResize => CShape::NeswResize,
        B::NotAllowed | B::NoDrop => CShape::NotAllowed,
        _ => CShape::Default,
    }
}

/// The frozen screen's own shapes (the names `Editor::pointer_shape` gives)
pub fn set_cursor(win: u32, shape: &str) {
    put(win, match shape {
        "crosshair" => CShape::Crosshair,
        "move" => CShape::Move,
        "pointer" => CShape::Pointer,
        "text" => CShape::Text,
        "nwse" => CShape::NwseResize,
        "nesw" => CShape::NeswResize,
        "ns" => CShape::NsResize,
        "ew" => CShape::EwResize,
        "grab" => CShape::Grab,
        "grabbing" => CShape::Grabbing,
        _ => CShape::Default,
    });
}

fn put(win: u32, s: CShape) {
    with_inner(|i| {
        let Ok(mut st) = i.st.try_borrow_mut() else { return };
        if st.cursor_want.get(&win) != Some(&s) {
            st.cursor_want.insert(win, s);
            st.apply_cursor();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a button's hand and every resize arrow reach the compositor as themselves, not as the plain arrow
    #[test]
    fn shapes_come_through() {
        assert!(shape_of(B::Pointer) == CShape::Pointer);
        assert!(shape_of(B::Grab) == CShape::Grab);
        assert!(shape_of(B::NsResize) == CShape::NsResize);
        assert!(shape_of(B::WResize) == CShape::EwResize);
        assert!(shape_of(B::SeResize) == CShape::NwseResize);
        assert!(shape_of(B::NeResize) == CShape::NeswResize);
        assert!(shape_of(B::Default) == CShape::Default);
    }
}
