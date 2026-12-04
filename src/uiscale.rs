//! The Settings / Library window's size on big screens (4 Dec 2026, the same rule as Echo's uiscale.rs). Slint draws
//! in the system's scale, so on a 2560x1440 screen at 100 % every text and button came out a quarter smaller than on
//! 1920x1080. Auto = the screen's size in the system's own scale against 1920x1080, half of the difference added
//! (1440p -> 115 %, 4K at 100 % -> 150 %, 4K at 150 % -> 115 %, 1080p -> 100 %), so nothing is scaled twice.
//! Settings > Appearance > Size picks it by hand instead (config `ui_scale`: 0 = Auto, 90 / 100 / 115 / 125 / 150).
//! How: winit's own scale change is swallowed and Slint gets "system scale x Lasso's size" instead, so everything is
//! drawn at that size and stays sharp. Looked at again when the window moves to another screen.
use crate::config::Config;
use slint::winit_030::{winit, EventResult, WinitWindowAccessor};
use slint::ComponentHandle;
use std::cell::{Cell, RefCell};

/// Auto's steps (nearest one wins)
const STEPS: [f64; 7] = [1.0, 1.15, 1.25, 1.33, 1.5, 1.75, 2.0];
/// Settings > Appearance > Size (0 = Auto)
pub const PICKS: [i32; 6] = [0, 90, 100, 115, 125, 150];
/// the least room the pages get, logical px: below it the size steps down (5 % steps, never under 100 %), so a big
/// size in a small window doesn't push the Library's buttons and the Settings list off the edges
const ROOM: (f64, f64) = (880.0, 560.0);

thread_local! {
    static WIN: RefCell<Option<slint::Weak<crate::LassoWindow>>> = const { RefCell::new(None) };
    static PICK: Cell<Option<i32>> = const { Cell::new(None) };
    /// (system scale, Lasso's size wanted, scale handed to Slint)
    static LAST: Cell<Option<(f64, f64, f32)>> = const { Cell::new(None) };
    /// the window's screen (physical size) + system scale, for the Settings hint
    static SCREEN: Cell<Option<(u32, u32, f64)>> = const { Cell::new(None) };
    static QUEUED: Cell<bool> = const { Cell::new(false) };
    /// the next fit may resize the window (first show / another screen); a pick in Settings or a resize never does
    static MAY_RESIZE: Cell<bool> = const { Cell::new(false) };
    static SEEN: Cell<bool> = const { Cell::new(false) };
    /// looks left for the window's screen while Wayland hasn't said which one it is yet
    static LOOKS: Cell<u32> = const { Cell::new(20) };
}

/// SLINT_SCALE_FACTOR set by hand: Slint's fixed scale wins, Lasso adds nothing
fn user_fixed() -> bool {
    std::env::var_os("SLINT_SCALE_FACTOR").is_some()
}

pub fn pick() -> i32 {
    if let Some(p) = PICK.with(|p| p.get()) {
        return p;
    }
    let v = Config::load().num("ui_scale") as i32;
    let p = if PICKS.contains(&v) { v } else { 0 };
    PICK.with(|x| x.set(Some(p)));
    p
}

/// Lasso's size for a screen of `mon` physical px at system scale `os`
pub fn factor(pick: i32, mon: Option<(u32, u32)>, os: f64) -> f64 {
    match pick {
        90 => 0.9,
        100 => 1.0,
        115 => 1.15,
        125 => 1.25,
        150 => 1.5,
        _ => auto(mon, os),
    }
}

fn auto(mon: Option<(u32, u32)>, os: f64) -> f64 {
    let Some((w, h)) = fake_screen().or(mon) else { return 1.0 };
    if w == 0 || h == 0 || os <= 0.0 {
        return 1.0;
    }
    // both ways, so an ultrawide 3440x1440 counts as 1440 high and a 2560x1080 as 1080
    let r = (w as f64 / os / 1920.0).min(h as f64 / os / 1080.0);
    if r <= 1.0 {
        return 1.0;
    }
    // the full ratio (1440p -> 133 %) is too big, 100 % too small: half of it (Echo since 11 Nov 2026)
    let r = 1.0 + (r - 1.0) * 0.5;
    STEPS.iter().copied().min_by(|a, b| (a - r).abs().total_cmp(&(b - r).abs())).unwrap_or(1.0)
}

/// size `k` as far as a `phys` window at system scale `os` has room for it (see ROOM)
fn capped(k: f64, phys: (u32, u32), os: f64) -> f64 {
    if k <= 1.0 || phys.0 == 0 || phys.1 == 0 || os <= 0.0 {
        return k;
    }
    let fit = (phys.0 as f64 / os / ROOM.0).min(phys.1 as f64 / os / ROOM.1);
    k.min(((fit * 20.0 + 1e-6).floor() / 20.0).max(1.0))
}

/// test hook: LASSO_SCREEN=1920x1080 = pretend the window's screen has that size (Auto only)
fn fake_screen() -> Option<(u32, u32)> {
    let v = std::env::var("LASSO_SCREEN").ok()?;
    let (w, h) = v.split_once('x')?;
    Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
}

pub fn install(w: &crate::LassoWindow) {
    WIN.with(|x| *x.borrow_mut() = Some(w.as_weak()));
}

/// the window's winit hook, first thing: Some(result) = handled here
pub fn event(win: &slint::Window, ev: &winit::event::WindowEvent) -> Option<EventResult> {
    if user_fixed() {
        return None;
    }
    use winit::event::WindowEvent as E;
    match ev {
        // the system's scale changed (another screen / a system setting): Lasso's own value instead of winit's
        E::ScaleFactorChanged { .. } => {
            queue(true);
            Some(EventResult::PreventDefault)
        }
        E::Moved(_) => {
            queue(true);
            None
        }
        E::Resized(_) => {
            queue(false);
            None
        }
        // the mouse or the focus came back: the window may be on another screen now (Wayland sends no Moved)
        E::CursorEntered { .. } | E::Focused(true) if other_screen(win) => {
            queue(true);
            None
        }
        _ => {
            // first event, or Slint holds winit's own value again
            if !SEEN.with(|s| s.replace(true)) || LAST.with(|l| l.get()).is_none_or(|(_, _, sf)| (sf - win.scale_factor()).abs() > 0.0005) {
                queue(true);
            }
            None
        }
    }
}

/// Settings > Appearance > Size picked (config already saved): like a zoom - the window stays, what's in it changes
pub fn changed(v: i32) {
    PICK.with(|p| p.set(Some(if PICKS.contains(&v) { v } else { 0 })));
    queue(false);
}

/// what Auto gives on this screen, for the Settings row
pub fn hint() -> String {
    match SCREEN.with(|s| s.get()) {
        Some((w, h, os)) => format!("Auto is {:.0} % on this screen ({w} x {h}).", factor(0, Some((w, h)), os) * 100.0),
        None => "Auto makes everything a bit bigger on big screens (115 % on 1440p).".into(),
    }
}

/// never change sizes from inside winit's callback: after this event
fn queue(may_resize: bool) {
    if may_resize {
        MAY_RESIZE.with(|m| m.set(true));
    }
    if QUEUED.with(|q| q.replace(true)) {
        return;
    }
    slint::Timer::single_shot(std::time::Duration::ZERO, || {
        QUEUED.with(|q| q.set(false));
        if let Some(w) = WIN.with(|x| x.borrow().as_ref().and_then(|w| w.upgrade())) {
            fit(&w);
        }
    });
}

struct Screen {
    os: f64,
    mon: Option<(u32, u32)>,
    rect: Option<(i32, i32, u32, u32)>,
    pos: Option<(i32, i32)>,
    fixed: bool,
}

fn screen_of(win: &slint::Window) -> Option<Screen> {
    win.with_winit_window(|w| {
        let m = w.current_monitor();
        Screen {
            os: w.scale_factor(),
            mon: m.as_ref().map(|m| (m.size().width, m.size().height)),
            rect: m.as_ref().map(|m| (m.position().x, m.position().y, m.size().width, m.size().height)),
            pos: w.outer_position().ok().map(|p| (p.x, p.y)),
            fixed: w.is_maximized() || w.fullscreen().is_some(),
        }
    })
}

fn other_screen(win: &slint::Window) -> bool {
    let Some(s) = screen_of(win) else { return false };
    s.mon.is_some_and(|m| SCREEN.with(|x| x.get()).map(|(w, h, _)| (w, h)) != Some(m))
}

fn fit(w: &crate::LassoWindow) {
    let win = w.window();
    let may_resize = MAY_RESIZE.with(|m| m.replace(false));
    let Some(s) = screen_of(win) else { return };
    if let Some((mw, mh)) = s.mon {
        SCREEN.with(|x| x.set(Some((mw, mh, s.os))));
    }
    // Wayland says which screen the window is on only a moment after it opened: the last one known until then, and
    // another look soon
    let mon = s.mon.or(SCREEN.with(|x| x.get()).map(|(w, h, _)| (w, h)));
    match s.mon {
        Some(_) => LOOKS.with(|l| l.set(20)),
        None => {
            if LOOKS.with(|l| l.replace(l.get().saturating_sub(1))) > 0 {
                slint::Timer::single_shot(std::time::Duration::from_millis(100), || queue(true));
            }
        }
    }
    let k = factor(pick(), mon, s.os);
    let have = win.scale_factor();
    let first = LAST.with(|l| l.get()).is_none();
    let k_old = LAST.with(|l| l.get()).map_or(have as f64 / s.os, |(_, k, _)| k);
    let mut phys = win.size();
    if may_resize && (k - k_old).abs() > 0.001 && !s.fixed && phys.width > 0 && phys.height > 0 {
        // first show / another screen: the window keeps its size in Lasso's pixels (grows with the size), never larger
        // than the screen
        let r = k / k_old;
        let (mw, mh) = s.mon.unwrap_or((u32::MAX, u32::MAX));
        let nw = ((phys.width as f64 * r).round() as u32).min((mw as f64 * 0.96) as u32).max(200);
        let nh = ((phys.height as f64 * r).round() as u32).min((mh as f64 * 0.92) as u32).max(150);
        if nw != phys.width || nh != phys.height {
            win.set_size(slint::PhysicalSize::new(nw, nh));
            if let (true, Some((mx, my, mw, mh)), Some((x, y))) = (first, s.rect, s.pos) {
                // grown past the right / bottom edge: back in
                let (nx, ny) = (x.min(mx + mw as i32 - nw as i32 - 8).max(mx), y.min(my + mh as i32 - nh as i32 - 48).max(my));
                if (nx, ny) != (x, y) {
                    win.set_position(slint::PhysicalPosition::new(nx, ny));
                }
            }
            phys = slint::PhysicalSize::new(nw, nh);
        }
    }
    let ke = capped(k, (phys.width, phys.height), s.os);
    let want = (s.os * ke) as f32;
    LAST.with(|l| l.set(Some((s.os, k, want))));
    w.global::<crate::SS>().set_ui_scale_hint(hint().into());
    if (want - have).abs() < 0.0005 {
        return;
    }
    crate::log::line("ui", &format!("size: screen {:?} at {:.0} %, Lasso {:.0} % (pick {}), window {}x{} -> scale {want:.3}", s.mon, s.os * 100.0, k * 100.0, pick(), phys.width, phys.height));
    win.dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged { scale_factor: want });
    win.dispatch_event(slint::platform::WindowEvent::Resized { size: win.size().to_logical(want) });
    win.request_redraw();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_sizes_like_echo() {
        assert_eq!(factor(0, Some((1920, 1080)), 1.0), 1.0);
        assert_eq!(factor(0, Some((2560, 1440)), 1.0), 1.15);
        // the system already scales 1440p by 125 %: nothing more
        assert_eq!(factor(0, Some((2560, 1440)), 1.25), 1.0);
        assert_eq!(factor(0, Some((3840, 2160)), 1.0), 1.5);
        assert_eq!(factor(0, Some((3840, 2160)), 1.5), 1.15);
        assert_eq!(factor(0, Some((3440, 1440)), 1.0), 1.15);
        assert_eq!(factor(0, Some((1366, 768)), 1.0), 1.0);
        assert_eq!(factor(0, None, 1.0), 1.0);
        assert_eq!(factor(125, Some((1920, 1080)), 1.0), 1.25);
    }

    #[test]
    fn a_small_window_steps_the_size_down() {
        // 1100 x 700 at 150 %: room for 125 % only
        assert_eq!(capped(1.5, (1100, 700), 1.0), 1.25);
        assert_eq!(capped(1.15, (2000, 1200), 1.0), 1.15);
        // never under 100 %, and a pick under 100 % stays
        assert_eq!(capped(1.5, (640, 440), 1.0), 1.0);
        assert_eq!(capped(0.9, (640, 440), 1.0), 0.9);
    }
}
