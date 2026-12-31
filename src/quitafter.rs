//! "Quit after copying or saving" (setting `quit_after`, off by default; 21 Dec 2026, asked for by a user who starts
//! Lasso from their own shortcuts and scripts): once a capture was copied or saved, Lasso quits, and the next
//! `lasso --region` (or any other start with a command) starts a fresh one. Lasso's own global hotkeys stop with it.
//!
//! The clipboard: on KDE / wlroots Lasso itself serves what it copied (wl.rs data-control), so quitting at once would
//! empty it. Before quitting, Lasso hands the picture to `wl-copy` when it's installed; without it, Lasso waits until
//! something else holds the clipboard (KDE's clipboard history takes it over at once, the next copy anywhere does too).
//! Windows and the wl-copy / xclip path keep the clipboard by themselves.

/// what was done with the capture leads to a quit: a copy or a save that happened (not a pin, a share link still
/// uploading, or Save as... whose dialog is still open)
pub fn wants_quit(on: bool, what: &str, done: bool) -> bool {
    on && done && matches!(what, "copy" | "save" | "copysave")
}

/// Quit in a moment: the done sound plays first, and on Linux the clipboard is handed over or waited for
pub fn quit_soon() {
    crate::log::line("app", "quit after copying / saving (Settings > Saving & copying)");
    let t = slint::Timer::default();
    let mut waited = 0u32;
    // only Linux hands the clipboard over
    #[cfg_attr(not(target_os = "linux"), allow(unused_mut))]
    let mut handed = false;
    t.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(500), move || {
        waited += 1;
        if waited < 2 {
            return;
        }
        #[cfg(target_os = "linux")]
        {
            if let Some(items) = crate::wl::clipboard_items() {
                if !handed {
                    handed = true;
                    if hand_to_wl_copy(&items) {
                        crate::log::line("app", "quit after: the clipboard went to wl-copy");
                    } else {
                        crate::log::line("app", "quit after: no wl-copy - waiting until something else holds the clipboard");
                    }
                }
                return;
            }
        }
        let _ = handed;
        let _ = slint::quit_event_loop();
    });
    // the timer lives until the event loop ends
    std::mem::forget(t);
}

/// wl-copy takes the first picture type (or the text) and serves it after Lasso is gone; Lasso's own source is then
/// cancelled, which is what quit_soon waits for
#[cfg(target_os = "linux")]
fn hand_to_wl_copy(items: &[(String, std::sync::Arc<Vec<u8>>)]) -> bool {
    use std::io::Write;
    let Some((mime, data)) = items.iter().find(|(m, _)| m.starts_with("image/")).or_else(|| items.first()) else { return false };
    let Ok(mut c) = std::process::Command::new("wl-copy").args(["--type", mime]).stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn() else { return false };
    let ok = c.stdin.take().is_some_and(|mut s| s.write_all(data).is_ok());
    // wl-copy forks to serve the clipboard: the first process ends at once
    ok && c.wait().is_ok_and(|s| s.success())
}

#[cfg(test)]
mod tests {
    use super::wants_quit;

    #[test]
    fn only_a_finished_copy_or_save_quits() {
        assert!(wants_quit(true, "copy", true));
        assert!(wants_quit(true, "save", true));
        assert!(wants_quit(true, "copysave", true));
        assert!(!wants_quit(false, "copy", true), "off by default");
        assert!(!wants_quit(true, "save", false), "a save that failed keeps Lasso");
        assert!(!wants_quit(true, "pin", true), "a pin lives in Lasso");
        assert!(!wants_quit(true, "link", true), "a share link is still uploading");
        assert!(!wants_quit(true, "save_as", true), "Save as... still has its dialog open");
    }
}
