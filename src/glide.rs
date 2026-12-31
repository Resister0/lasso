//! The mouse wheel in the Settings / Library window (4 Dec 2026, like Echo): Slint moves 60 px per wheel notch in one
//! jump, which felt slow on every screen. Each notch is 160 px now (about what a browser does), given out once per
//! drawn frame and easing out over ~150 ms, so it glides at the monitor's refresh rate. Touchpads (pixel steps) are
//! left alone. LASSO_SCROLL=<px> changes the step (0 = Slint's own scrolling).
use slint::winit_030::{winit, EventResult};
use slint::ComponentHandle;
use std::cell::RefCell;
use std::time::Instant;

#[derive(Default)]
struct Glide {
    left_x: f32,
    left_y: f32,
    last: Option<Instant>,
    /// where the mouse is, logical px (the wheel scrolls what's under it)
    pos: (f32, f32),
}

thread_local! {
    static G: RefCell<Glide> = RefCell::new(Glide::default());
}

fn step_px() -> f32 {
    std::env::var("LASSO_SCROLL").ok().and_then(|v| v.parse().ok()).unwrap_or(160.0)
}

/// the share of `left` given out in a frame `dt` seconds after the last one (~95 % after 150 ms, same at 60 or 240 Hz)
fn take(left: &mut f32, dt: f32) -> f32 {
    let k = 1.0 - (-dt.clamp(0.001, 0.05) / 0.05).exp();
    let t = if left.abs() < 0.75 { *left } else { *left * k };
    *left -= t;
    t
}

/// after every drawn frame: the next share of the glide
pub fn install(w: &crate::LassoWindow) {
    let ww = w.as_weak();
    let r = w.window().set_rendering_notifier(move |state, _| {
        if !matches!(state, slint::RenderingState::AfterRendering) {
            return;
        }
        let step = G.with(|g| {
            let mut g = g.borrow_mut();
            if g.left_x == 0.0 && g.left_y == 0.0 {
                return None;
            }
            let now = Instant::now();
            let dt = g.last.map(|t| (now - t).as_secs_f32()).unwrap_or(1.0 / 120.0);
            g.last = Some(now);
            let (x, y) = (take(&mut g.left_x, dt), take(&mut g.left_y, dt));
            Some((x, y, g.pos))
        });
        if let Some((x, y, (px, py))) = step {
            let ww = ww.clone();
            // after the frame (not inside the renderer): scroll, which asks for the next frame too
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(w) = ww.upgrade() {
                    w.window().dispatch_event(slint::platform::WindowEvent::PointerScrolled { position: slint::LogicalPosition::new(px, py), delta_x: x, delta_y: y });
                    w.window().request_redraw();
                }
            });
        }
    });
    if let Err(e) = r {
        crate::log::line("ui", &format!("wheel glide off: {e:?}"));
    }
}

/// the window's winit hook: Some(result) = handled here
pub fn event(win: &slint::Window, ev: &winit::event::WindowEvent) -> Option<EventResult> {
    use winit::event::{MouseScrollDelta, WindowEvent as E};
    match ev {
        E::CursorMoved { position, .. } => {
            let sf = win.scale_factor() as f64;
            G.with(|g| g.borrow_mut().pos = ((position.x / sf) as f32, (position.y / sf) as f32));
            None
        }
        E::MouseWheel { delta: MouseScrollDelta::LineDelta(dx, dy), .. } => {
            let step = step_px();
            if step <= 0.0 {
                return None;
            }
            G.with(|g| {
                let mut g = g.borrow_mut();
                // a turn the other way stops the glide at once
                if g.left_y * dy < 0.0 {
                    g.left_y = 0.0;
                }
                if g.left_x * dx < 0.0 {
                    g.left_x = 0.0;
                }
                if g.left_x == 0.0 && g.left_y == 0.0 {
                    g.last = None;
                }
                g.left_x += dx * step;
                g.left_y += dy * step;
            });
            win.request_redraw();
            Some(EventResult::PreventDefault)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::take;

    #[test]
    fn one_notch_glides_out_completely() {
        let mut left = 160.0;
        let mut moved = 0.0;
        let mut frames = 0;
        while left != 0.0 && frames < 1000 {
            moved += take(&mut left, 1.0 / 144.0);
            frames += 1;
        }
        assert!((moved - 160.0f32).abs() < 0.001);
        // done in well under half a second at 144 Hz
        assert!(frames < 72, "{frames} frames");
        // the first frame moves a good part at once, not a crawl
        let mut l = 160.0;
        assert!(take(&mut l, 1.0 / 60.0) > 30.0);
    }
}
