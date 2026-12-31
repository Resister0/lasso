//! The Library's drag-select box (3 Dec 2026), like on the Windows desktop or in Explorer: press on empty space
//! in the grid and drag, every picture the box touches is selected. A plain drag replaces the selection, a drag
//! with Ctrl (or Shift) adds to what was selected before. The box itself and which tiles it touches live in
//! ui/library.slint; this file only keeps the selection right while the box moves. No Slint here.

#[derive(Default)]
pub struct Band {
    on: bool,
    /// what stays selected whatever the box does (the selection at the start of a Ctrl drag, else nothing)
    base: Vec<String>,
    /// the pictures the box touches right now, in the order it reached them
    inside: Vec<String>,
}

impl Band {
    /// The box starts. `current` = what is selected now; `add` = Ctrl / Shift held.
    pub fn start(&mut self, current: &[String], add: bool) {
        self.on = true;
        self.base = if add { current.to_vec() } else { vec![] };
        self.inside.clear();
    }

    pub fn active(&self) -> bool {
        self.on
    }

    /// A tile says the box reached it or left it. Returns true when the selection changed.
    /// A tile that only stops touching after the box is gone (the box going away hides every tile at once) is ignored.
    pub fn touch(&mut self, key: &str, inside: bool) -> bool {
        if !self.on {
            return false;
        }
        let at = self.inside.iter().position(|k| k == key);
        match (inside, at) {
            (true, None) => {
                self.inside.push(key.to_string());
                !self.base.iter().any(|k| k == key)
            }
            (false, Some(i)) => {
                self.inside.remove(i);
                !self.base.iter().any(|k| k == key)
            }
            _ => false,
        }
    }

    /// The selection while the box is out: the kept ones first, then the touched ones (each once)
    pub fn selection(&self) -> Vec<String> {
        let mut out = self.base.clone();
        for k in &self.inside {
            if !out.contains(k) {
                out.push(k.clone());
            }
        }
        out
    }

    /// The mouse button is up: the selection stays as it is, the box forgets the rest.
    pub fn end(&mut self) {
        self.on = false;
        self.base.clear();
        self.inside.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn plain_drag_replaces_the_selection() {
        let mut b = Band::default();
        b.start(&keys(&["old"]), false);
        assert_eq!(b.selection(), Vec::<String>::new());
        assert!(b.touch("a", true));
        assert!(b.touch("b", true));
        assert_eq!(b.selection(), keys(&["a", "b"]));
    }

    #[test]
    fn shrinking_the_box_drops_what_it_left() {
        let mut b = Band::default();
        b.start(&[], false);
        b.touch("a", true);
        b.touch("b", true);
        assert!(b.touch("a", false));
        assert_eq!(b.selection(), keys(&["b"]));
        // the same tile twice changes nothing
        assert!(!b.touch("b", true));
        assert!(!b.touch("a", false));
    }

    #[test]
    fn ctrl_drag_adds_and_keeps_the_old_ones() {
        let mut b = Band::default();
        b.start(&keys(&["x", "a"]), true);
        assert_eq!(b.selection(), keys(&["x", "a"]));
        // "a" was selected already: touching it is no change, leaving it keeps it
        assert!(!b.touch("a", true));
        assert!(b.touch("c", true));
        assert_eq!(b.selection(), keys(&["x", "a", "c"]));
        assert!(!b.touch("a", false));
        assert_eq!(b.selection(), keys(&["x", "a", "c"]));
    }

    #[test]
    fn nothing_counts_after_the_button_is_up() {
        let mut b = Band::default();
        assert!(!b.touch("a", true));
        b.start(&[], false);
        b.touch("a", true);
        b.end();
        assert!(!b.active());
        // the tiles report "left" when the box disappears: no change
        assert!(!b.touch("a", false));
    }

    #[test]
    fn many_tiles() {
        let mut b = Band::default();
        b.start(&[], false);
        for i in 0..500 {
            b.touch(&format!("k{i}"), true);
        }
        for i in 0..250 {
            b.touch(&format!("k{i}"), false);
        }
        let s = b.selection();
        assert_eq!(s.len(), 250);
        assert_eq!(s[0], "k250");
    }
}
