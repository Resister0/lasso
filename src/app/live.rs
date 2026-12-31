//! What a drag shows: the screen is brought up to date once per screen frame, however often the mouse reports (gaming
//! mice send 1000-8000 moves a second), and then only the moving shapes are drawn again.

use super::{layer_image, App, Overlay, View};
use crate::shapes::IR;
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

/// The moving shapes: which, their picture and where it goes
pub(super) struct LivePic {
    idx: Vec<usize>,
    img: Option<(Image, IR)>,
}

/// Do moves wait for the screen's next frame? On Lasso's own surfaces, where every move of the mouse comes in. Windows
/// and normal windows already get the newest position only.
pub(super) fn by_frame() -> bool {
    #[cfg(target_os = "linux")]
    return crate::wl::active();
    #[cfg(not(target_os = "linux"))]
    false
}

impl App {
    /// Bring the screen up to date: with its next frame where moves wait for that, else now
    pub(super) fn sync_soon(&mut self, i: usize) {
        if by_frame() {
            self.moved = Some(i);
        } else {
            self.sync_all();
        }
    }

    /// A screen is ready for its next picture
    #[cfg(target_os = "linux")]
    pub fn frame(&mut self) {
        let Some(i) = self.moved.take() else { return };
        if !self.showing || i >= self.outs.len() {
            return;
        }
        let t = std::time::Instant::now();
        self.sync_all();
        if std::env::var_os("LASSO_DEBUG_WL").is_some() {
            crate::log::line("app", &format!("move sync {} us", t.elapsed().as_micros()));
        }
        self.cursor(i);
    }

    /// Made once for every monitor: the moving shapes' picture and the layer below it, or (nothing moves) the whole layer
    pub(super) fn live_picture(&mut self, src: usize) -> Option<LivePic> {
        let e = self.ed.as_ref()?;
        let b = e.box_ir()?;
        let Some(l) = e.live() else {
            self.rest_img = None;
            if !e.doc.shapes.is_empty() && self.layer_img.as_ref().map(|l| l.0) != Some((src, e.version)) {
                self.layer_img = Some(((src, e.version), layer_image(&e.doc, b)));
            }
            return None;
        };
        if self.rest_img.as_ref().map(|r| &r.0) != Some(&l.idx) {
            self.rest_img = Some((l.idx.clone(), e.still(&l).map(|d| layer_image(&d, b))));
        }
        let img = e.live_area(&l, &b).map(|a| {
            let mut buf = SharedPixelBuffer::<Rgba8Pixel>::new(a.w as u32, a.h as u32);
            if let Some(mut pm) = tiny_skia::PixmapMut::from_bytes(buf.make_mut_bytes(), a.w as u32, a.h as u32) {
                e.draw_live(&l, a, &mut pm);
            }
            (Image::from_rgba8_premultiplied(buf), a)
        });
        Some(LivePic { idx: l.idx, img })
    }

    /// The drawn shapes on monitor `i`, which sees the picture through `v`
    pub(super) fn show_layers(&mut self, i: usize, v: View, sc: f32, live: Option<&LivePic>) {
        let Some(e) = self.ed.as_ref() else { return };
        let o = &mut self.outs[i];
        let c = &o.comp;
        let lg = |x: f32| x / sc;
        let place_layer = |c: &Overlay, b: IR| {
            let r = v.rect(&b.f());
            c.set_lx(lg(r.x));
            c.set_ly(lg(r.y));
            c.set_lw(lg(r.w));
            c.set_lh(lg(r.h));
        };
        if let (Some(l), Some(b)) = (live, e.box_ir()) {
            if o.live_idx != l.idx {
                o.live_idx = l.idx.clone();
                o.layer_ver = u64::MAX;
                match self.rest_img.as_ref().and_then(|r| r.1.as_ref()) {
                    Some(img) => {
                        c.set_layer(img.clone());
                        place_layer(c, b);
                        c.set_show_layer(true);
                    }
                    None => c.set_show_layer(false),
                }
            }
            match &l.img {
                Some((img, area)) => {
                    c.set_live(img.clone());
                    let r = v.rect(&area.f());
                    c.set_live_x(lg(r.x));
                    c.set_live_y(lg(r.y));
                    c.set_live_w(lg(r.w));
                    c.set_live_h(lg(r.h));
                    c.set_show_live(true);
                }
                None => c.set_show_live(false),
            }
            return;
        }
        if !o.live_idx.is_empty() {
            o.live_idx.clear();
            c.set_show_live(false);
            c.set_live(Image::default());
        }
        // the drawn layer: only while there are shapes
        if e.doc.shapes.is_empty() {
            c.set_show_layer(false);
        } else if o.layer_ver != e.version {
            o.layer_ver = e.version;
            match (e.box_ir(), self.layer_img.as_ref()) {
                (Some(b), Some((_, img))) => {
                    c.set_layer(img.clone());
                    place_layer(c, b);
                    c.set_show_layer(true);
                }
                _ => c.set_show_layer(false),
            }
        }
    }

    /// The pointer over monitor `i`'s frozen screen. Over a bar the button under it says which.
    pub(super) fn cursor(&self, i: usize) {
        let (Some(o), Some(e)) = (self.outs.get(i), self.ed.as_ref()) else { return };
        // the pointer's monitor shows no part of the box: it looks + acts like picking there (a drag = a new box)
        let elsewhere = self.parts.len() > 1 && self.out_at(e.view.to_screen(e.mouse)).is_some_and(|j| !self.box_here(j));
        let shape = e.pointer_shape(elsewhere);
        o.comp.set_canvas_pointer(shape.into());
        #[cfg(target_os = "linux")]
        if !o.comp.get_over_ui() {
            crate::wl::set_cursor(o.win, shape);
        }
    }
}
