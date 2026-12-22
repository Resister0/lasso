//! The one bar under the box (ui/dock.slint): which tools and buttons it has, what its colour panel shows, the presses on
//! both and the keys the hex field takes.

use super::{emoji_model, sh, App, OCR_ICON, QR_ICON, TOOL_ICONS};
use crate::config::Config;
use crate::editor::{Editor, Phase, PALETTE};
use crate::keys::{self, KeyEv, Keymap};
use crate::mycolours::{self as my, Rgb};
use crate::shapes::{Kind, Tool};
use crate::{BarItem, Dk, Overlay, ToolItem};
use slint::{ComponentHandle, Image, Model, ModelRc, VecModel};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Panel {
    #[default]
    None,
    Colour,
    More,
}

/// The picker's two pictures and what they were made for (hue in 1/1024, height of the strip in px)
struct Pics {
    hue: u32,
    px: u32,
    field: Image,
    strip: Image,
}

/// Built on start and when the settings change only: a model set every frame repaints everything
struct Row {
    acts: ModelRc<BarItem>,
    main: BarItem,
    more: ModelRc<ToolItem>,
}

pub(super) struct Dock {
    tools: ModelRc<ToolItem>,
    /// the buttons of a new capture, and of a library picture (it has "Save as a copy" too)
    new: Row,
    lib: Row,
    mine: ModelRc<slint::Color>,
    kept: Vec<Rgb>,
    undo_key: String,
    redo_key: String,
    open: Panel,
    /// what's typed into the hex field so far (None = it isn't being edited)
    hex: Option<String>,
    /// the picker's own place: a grey has no hue and black no saturation, so they can't come from the colour alone
    hsv: [f32; 3],
    pics: Option<Pics>,
}

impl Default for Dock {
    fn default() -> Dock {
        let row = || Row { acts: ModelRc::default(), main: BarItem::default(), more: ModelRc::default() };
        Dock { tools: ModelRc::default(), new: row(), lib: row(), mine: ModelRc::default(), kept: vec![], undo_key: String::new(), redo_key: String::new(), open: Panel::None, hex: None, hsv: [0.0; 3], pics: None }
    }
}

/// used less often: behind "More", unless the user made an own order (then the first ten are in the bar)
const RARE: [Tool; 6] = [Tool::Crop, Tool::Spotlight, Tool::Picker, Tool::Measure, Tool::Magnify, Tool::Emoji];
const IN_BAR: usize = 10;

/// (in the bar, behind More)
fn split_tools(order: &[Tool], hidden: &[String], own_order: bool) -> (Vec<Tool>, Vec<Tool>) {
    let shown: Vec<Tool> = order.iter().copied().filter(|t| *t == Tool::Select || !hidden.iter().any(|h| h == t.id())).collect();
    if own_order {
        let n = shown.len().min(IN_BAR);
        return (shown[..n].to_vec(), shown[n..].to_vec());
    }
    shown.into_iter().partition(|t| !RARE.contains(t))
}

/// what a press on the filled button does
fn main_action(ids: &[&str]) -> &'static str {
    if ids.contains(&"done") { "done" } else { "copy" }
}

/// (the icons, the filled button's id and text). "done" is the filled one and says what Enter does; the button that would
/// do the same isn't there twice. Without "done" it's Copy.
fn split_buttons(ids: &[&'static str], enter: &str) -> (Vec<&'static str>, Option<(&'static str, &'static str)>) {
    if !ids.contains(&"done") {
        let main = ids.contains(&"copy").then_some(("copy", "Copy"));
        return (ids.iter().copied().filter(|i| *i != "copy").collect(), main);
    }
    let (same, text) = match enter {
        "save" => ("save", "Save"),
        "copysave" => ("copy_save", "Copy + save"),
        "link" => ("link", "Share link"),
        _ => ("copy", "Copy"),
    };
    (ids.iter().copied().filter(|i| *i != "done" && *i != same).collect(), Some((same, text)))
}

/// the four sizes in the panel
fn sizes(t: Tool) -> [f32; 4] {
    match t {
        Tool::Text => [16.0, 24.0, 36.0, 56.0],
        Tool::Step => [20.0, 28.0, 40.0, 56.0],
        Tool::Blur => [5.0, 10.0, 18.0, 30.0],
        Tool::Highlight => [10.0, 18.0, 28.0, 44.0],
        Tool::Measure => [1.0, 2.0, 4.0, 7.0],
        Tool::Magnify => [1.5, 2.0, 3.0, 4.0],
        Tool::Emoji => [48.0, 72.0, 120.0, 200.0],
        _ => [2.0, 4.0, 7.0, 12.0],
    }
}

/// where a size lies among the four, 0..1
fn weight(v: f32, s: &[f32; 4]) -> f32 {
    let at = (0..3).find(|&i| v <= s[i + 1]).map(|i| i as f32 + (v - s[i]) / (s[i + 1] - s[i])).unwrap_or(3.0);
    (at / 3.0).clamp(0.0, 1.0)
}

fn size_text(t: Tool, v: f32) -> String {
    match t {
        Tool::Magnify => format!("{v:.1}×"),
        Tool::Blur => format!("{}", v as i32),
        _ => format!("{} px", v as i32),
    }
}

fn paint(c: Rgb) -> slint::Color {
    slint::Color::from_rgb_u8(c[0], c[1], c[2])
}

fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

impl Dock {
    pub(super) fn rebuild(&mut self, cfg: &Config, km: &Keymap) {
        let hidden: Vec<String> = cfg.get("hidden_tools").split(',').map(|s| s.trim().to_string()).collect();
        let (bar, rare) = split_tools(&cfg.tool_order(), &hidden, !cfg.get("tool_order").trim().is_empty());
        let tool = |t: &Tool| ToolItem { id: sh(t.id()), icon: sh(TOOL_ICONS[t.index()]), key: sh(km.all(t.id())), name: sh(t.name()), sep: false };
        self.tools = model(bar.iter().map(tool).collect());
        let ids = keys::bar_list(cfg.get("bar"));
        let mut lib = ids.clone();
        if !lib.contains(&"save_copy") {
            let at = lib.iter().position(|id| *id == "done").unwrap_or(lib.len());
            lib.insert(at, "save_copy");
        }
        let row = |ids: &[&'static str]| {
            let (icons, main) = split_buttons(ids, cfg.get("enter_does"));
            let mut more: Vec<ToolItem> = rare.iter().map(tool).collect();
            // "" = the drawing the bar's button of that name has
            let mut add = |id: &str, icon: &str, name: &str, sep: bool| {
                if !ids.contains(&id) {
                    more.push(ToolItem { id: sh(id), icon: sh(icon), key: sh(km.first(id)), name: sh(name), sep });
                }
            };
            add("copy_text", OCR_ICON, "Copy text", true);
            add("qr", QR_ICON, "Read QR code", false);
            add("pin", "", "Pin to the screen", false);
            add("library", "", "Library", true);
            add("settings", "", "Settings", false);
            add("keys", "", "Keys", false);
            add("close", "", "Close", false);
            Row {
                acts: model(icons.iter().map(|id| BarItem { id: sh(*id), text: sh(keys::bar_text(id)), kbd: sh(km.first(id)) }).collect()),
                main: main.map(|(id, text)| BarItem { id: sh(id), text: sh(text), kbd: sh(km.first(main_action(ids))) }).unwrap_or_default(),
                more: model(more),
            }
        };
        self.new = row(&ids);
        self.lib = row(&lib);
        (self.undo_key, self.redo_key) = (km.first("undo"), km.first("redo"));
        self.keep(my::kept(cfg.get("my_colours")));
    }

    fn keep(&mut self, v: Vec<Rgb>) {
        self.mine = model(v.iter().map(|c| paint(*c)).collect());
        self.kept = v;
    }

    /// what stays the same between captures
    pub(super) fn dress(&self, c: &Overlay) {
        let d = c.global::<Dk>();
        d.set_tools(self.tools.clone());
        d.set_palette(model(PALETTE.iter().map(|c| paint([c[0], c[1], c[2]])).collect()));
        d.set_undo_key(sh(self.undo_key.clone()));
        d.set_redo_key(sh(self.redo_key.clone()));
        self.buttons(c, false);
    }

    /// `lib`: a library picture is open
    pub(super) fn buttons(&self, c: &Overlay, lib: bool) {
        let d = c.global::<Dk>();
        let r = if lib { &self.lib } else { &self.new };
        d.set_acts(r.acts.clone());
        d.set_main(r.main.clone());
        d.set_more(r.more.clone());
    }

    pub(super) fn close(&mut self) {
        self.open = Panel::None;
        self.hex = None;
    }

    /// After each input: what the bar and its open panel show. `here` = this monitor has the bar, `sc` = its px per logical px.
    pub(super) fn show(&mut self, c: &Overlay, e: &Editor, here: bool, sc: f32) {
        let d = c.global::<Dk>();
        if e.phase == Phase::Pick || e.bars_hidden {
            self.close();
        }
        d.set_pop(match self.open {
            _ if !here => 0,
            Panel::None => 0,
            Panel::Colour => 1,
            Panel::More => 2,
        });
        let t = e.tool;
        d.set_tool(sh(t.id()));
        let in_bar = self.tools.iter().any(|x| x.id == t.id());
        d.set_more_icon(sh(if in_bar { "" } else { TOOL_ICONS[t.index()] }));
        d.set_can_undo(e.can_undo());
        d.set_can_redo(e.can_redo());
        // one selected shape: its own options, else the tool's
        let one = match e.sel.as_slice() {
            [i] => e.doc.shapes.get(*i),
            _ => None,
        };
        let st = one.and_then(|s| super::shape_tool(&s.kind)).unwrap_or(t);
        let style = e.styles[&st];
        let (size, fill, shadow) = one.map(|s| (s.size, s.fill, s.shadow)).unwrap_or((style.size, style.fill, style.shadow));
        // the shape's colour only when a new one would change it, else what the next shape gets
        let col = one.filter(|_| e.colour_goes_to_sel()).map(|s| s.color).unwrap_or(style.color);
        let col = [col[0], col[1], col[2]];
        d.set_now(paint(col));
        d.set_has_color(st.has_color());
        d.set_has_size(st.has_size());
        d.set_has_fill(st.has_fill());
        d.set_has_shadow(st.has_shadow());
        d.set_has_blur(st == Tool::Blur);
        d.set_has_emoji(st == Tool::Emoji);
        d.set_fill(fill);
        d.set_shadow(shadow);
        d.set_pixelate(e.pixelate);
        d.set_size_v(size);
        d.set_size_text(sh(size_text(st, size)));
        d.set_weight(weight(size, &sizes(st)));
        if st == Tool::Emoji {
            let now = match one.map(|s| &s.kind) {
                Some(Kind::Emoji { id, .. }) => id.clone(),
                _ => e.emoji.clone(),
            };
            let all = emoji_model();
            if let Some(p) = all.iter().find(|x| x.id == now) {
                d.set_emoji_pic(p.pic);
            }
            d.set_emoji(sh(now));
            d.set_emojis(all);
        }
        if !here || self.open != Panel::Colour {
            return;
        }
        d.set_shadow_name(sh(if st == Tool::Text { "Outline" } else { "Shadow" }));
        d.set_size_look(sh(match st {
            Tool::Text => "text",
            Tool::Step | Tool::Blur | Tool::Magnify | Tool::Emoji => "dot",
            _ => "line",
        }));
        if d.get_sizes().iter().ne(sizes(st)) {
            d.set_sizes(model(sizes(st).to_vec()));
        }
        d.set_mine(self.mine.clone());
        d.set_full(self.kept.len() >= my::KEEP);
        d.set_can_add(self.kept.len() < my::KEEP && !self.kept.contains(&col) && !PALETTE.iter().any(|p| p[..3] == col));
        self.follow(col);
        d.set_hue(self.hsv[0]);
        d.set_sat(self.hsv[1]);
        d.set_val(self.hsv[2]);
        let new = self.hex.as_ref().is_some_and(|h| h.is_empty());
        d.set_hex(sh(self.hex.clone().filter(|h| !h.is_empty()).unwrap_or_else(|| my::hex(col))));
        d.set_hex_edit(self.hex.is_some());
        d.set_hex_new(new);
        let (hue, px) = ((self.hsv[0] * 1024.0) as u32, (sc * 100.0) as u32);
        if self.pics.as_ref().is_none_or(|p| p.hue != hue || p.px != px) {
            let strip = self.pics.take().filter(|p| p.px == px).map(|p| p.strip);
            let at = |v: f32| (v * sc).round() as u32;
            self.pics = Some(Pics { hue, px, field: my::field(hue as f32 / 1024.0, at(218.0), at(120.0), 8.0 * sc), strip: strip.unwrap_or_else(|| my::hue_strip(at(218.0), at(10.0))) });
        }
        if let Some(p) = &self.pics {
            d.set_field(p.field.clone());
            d.set_strip(p.strip.clone());
        }
    }

    /// The picker's place for this colour, unless it's there already
    fn follow(&mut self, col: Rgb) {
        if my::from_hsv(self.hsv) == col {
            return;
        }
        let [h, s, v] = my::to_hsv(col);
        self.hsv = [if s > 0.0 { h } else { self.hsv[0] }, if v > 0.0 { s } else { self.hsv[1] }, v];
    }

    /// A key while the hex field is open. Some(colour) = use it.
    fn type_hex(&mut self, ev: &KeyEv) -> Option<Rgb> {
        let h = self.hex.as_mut()?;
        if ev.is("Escape") {
            self.hex = None;
        } else if ev.is("Return") {
            let c = my::parse_hex(h);
            self.hex = None;
            return c;
        } else if ev.is("BackSpace") {
            h.pop();
        } else if !ev.ctrl && !ev.alt {
            for ch in ev.text.chars().filter(|c| c.is_ascii_hexdigit()) {
                if h.len() < 6 {
                    h.push(ch.to_ascii_uppercase());
                }
            }
            if h.len() == 6 {
                return my::parse_hex(h);
            }
        }
        None
    }
}


impl App {
    /// The filled button's action; any other press stays as it is.
    pub(super) fn main_or<'a>(&self, c: &'a str) -> &'a str {
        if c == "main" { main_action(&keys::bar_list(self.cfg.get("bar"))) } else { c }
    }

    /// A press on the bar or a panel. False = an editor action, the usual way.
    pub(super) fn dock_command(&mut self, i: usize, c: &str) -> bool {
        let d = &mut self.dock;
        // any other press ends the typing
        if c != "hex" {
            d.hex = None;
        }
        match c {
            "pop:1" | "pop:2" => {
                let p = if c == "pop:1" { Panel::Colour } else { Panel::More };
                d.open = if d.open == p { Panel::None } else { p };
            }
            "hex" => d.hex = Some(String::new()),
            "eyedrop" => {
                d.close();
                if let Some(e) = self.ed.as_mut() {
                    e.start_eyedrop();
                }
                self.toast(i, "Click the colour you want");
            }
            "mine-add" => {
                let now = self.dock_colour();
                if let Some(c) = now.filter(|c| !self.dock.kept.contains(c)) {
                    let mut v = self.dock.kept.clone();
                    v.push(c);
                    self.keep_colours(v);
                }
            }
            _ => {
                let nth = |p: &str| c.strip_prefix(p).and_then(|n| n.parse::<usize>().ok()).filter(|n| *n < d.kept.len());
                if let Some(n) = nth("mine:") {
                    let c = d.kept[n];
                    if let Some(e) = self.ed.as_mut() {
                        e.set_color([c[0], c[1], c[2], 255]);
                    }
                } else if let Some(n) = nth("mine-out:") {
                    let mut v = d.kept.clone();
                    v.remove(n);
                    self.keep_colours(v);
                } else {
                    // a tool or a button: More closes, the emoji tool opens its stamps
                    if d.open == Panel::More {
                        d.open = if c == "emoji" { Panel::Colour } else { Panel::None };
                    }
                    return false;
                }
            }
        }
        self.sync_all();
        true
    }

    /// The colour the panel shows
    fn dock_colour(&self) -> Option<Rgb> {
        let i = self.ui_out();
        self.outs.get(i).map(|o| o.comp.global::<Dk>().get_now()).map(|c| [c.red(), c.green(), c.blue()])
    }

    fn keep_colours(&mut self, v: Vec<Rgb>) {
        let t = my::kept_text(&v);
        let mut c = Config::load();
        c.set("my_colours", t.clone());
        c.save();
        self.cfg.set("my_colours", t);
        self.dock.keep(v);
    }

    /// The picker's field (saturation, value) or strip (hue)
    pub(super) fn dock_pick(&mut self, i: usize, hue: Option<f32>, sv: Option<(f32, f32)>) {
        let d = &mut self.dock;
        d.hex = None;
        if let Some(h) = hue {
            d.hsv[0] = h;
        }
        if let Some((s, v)) = sv {
            (d.hsv[1], d.hsv[2]) = (s, v);
        }
        self.tint(i, my::from_hsv(self.dock.hsv));
    }

    fn tint(&mut self, i: usize, c: Rgb) {
        if let Some(e) = self.ed.as_mut() {
            e.tint([c[0], c[1], c[2], 255]);
        }
        self.sync_soon(i);
    }

    /// Keys the panels take before the editor sees them. True = taken.
    pub(super) fn dock_key(&mut self, i: usize, ev: &KeyEv) -> bool {
        if self.dock.hex.is_some() {
            if ev.ctrl && ev.is("v") {
                crate::clipboard::read_text(move |t| {
                    crate::with_app(|a| {
                        if let Some(c) = t.as_deref().and_then(my::parse_hex) {
                            a.dock.hex = None;
                            a.tint(i, c);
                        }
                    })
                });
            } else if let Some(c) = self.dock.type_hex(ev) {
                self.tint(i, c);
            }
        } else if !ev.is("Escape") {
            return false;
        } else if self.dock.open != Panel::None {
            self.dock.close();
        } else if !self.ed.as_mut().is_some_and(|e| e.end_eyedrop(None)) {
            return false;
        }
        self.sync_all();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rare_tools_are_behind_more() {
        let (bar, more) = split_tools(&Tool::ALL, &[], false);
        assert_eq!((bar.len(), bar[0]), (10, Tool::Select));
        assert_eq!(more, RARE);
        // a hidden tool is in neither, Select always is
        let (bar, more) = split_tools(&Tool::ALL, &["pen".into(), "emoji".into(), "select".into()], false);
        assert!(!bar.contains(&Tool::Pen) && !more.contains(&Tool::Emoji) && bar.contains(&Tool::Select));
        // an own order: the first ten, whichever they are
        let mut own = Tool::ALL.to_vec();
        own.reverse();
        let (bar, more) = split_tools(&own, &[], true);
        assert_eq!((bar[0], bar.len(), more.len()), (Tool::Emoji, 10, 6));
        let few: Vec<String> = Tool::ALL.iter().skip(3).map(|t| t.id().to_string()).collect();
        assert_eq!(split_tools(&own, &few, true), (vec![Tool::Pen, Tool::Crop, Tool::Select], vec![]));
    }

    #[test]
    fn the_filled_button_isnt_there_twice() {
        assert_eq!(main_action(&["save", "done"]), "done");
        assert_eq!(main_action(&["save", "copy"]), "copy");
        let all = ["save", "copy", "link", "done"];
        assert_eq!(split_buttons(&all, "copy"), (vec!["save", "link"], Some(("copy", "Copy"))));
        assert_eq!(split_buttons(&all, "save"), (vec!["copy", "link"], Some(("save", "Save"))));
        assert_eq!(split_buttons(&all, "link"), (vec!["save", "copy"], Some(("link", "Share link"))));
        assert_eq!(split_buttons(&all, "copysave").0, ["save", "copy", "link"]);
        assert_eq!(split_buttons(&["pin", "copy", "save"], "link"), (vec!["pin", "save"], Some(("copy", "Copy"))));
        assert_eq!(split_buttons(&["pin"], "copy"), (vec!["pin"], None));
        assert_eq!(split_buttons(&[], "copy"), (vec![], None));
    }

    #[test]
    fn sizes_fit_their_tool() {
        for t in Tool::ALL.into_iter().filter(|t| t.has_size()) {
            let (lo, hi, def) = t.size_range();
            let s = sizes(t);
            assert!(s.iter().all(|v| (lo..=hi).contains(v)) && s.is_sorted() && s.contains(&def), "{t:?}");
            assert_eq!((weight(lo, &s), weight(s[0], &s), weight(s[3], &s), weight(hi, &s)), (0.0, 0.0, 1.0, 1.0));
        }
    }

    #[test]
    fn typing_a_colour() {
        let mut d = Dock { hex: Some(String::new()), ..Default::default() };
        let mut key = |k: &str| {
            let text = if k.len() == 1 { k.to_string() } else { String::new() };
            d.type_hex(&KeyEv { key: k.into(), text, ..Default::default() })
        };
        for k in ["#", "f", "z", "f", "2", "d", "9"] {
            assert_eq!(key(k), None);
        }
        assert_eq!(key("5"), Some([0xff, 0x2d, 0x95]), "used as soon as it's whole");
        key("7");
        key("BackSpace");
        assert_eq!(key("Return"), None, "five digits are no colour");
        assert!(d.hex.is_none());
        d.hex = Some("e43".into());
        assert_eq!(d.type_hex(&KeyEv { key: "Return".into(), ..Default::default() }), Some([0xee, 0x44, 0x33]));
    }

    /// dragged to black or grey and back: the hue stays where it was
    #[test]
    fn the_picker_keeps_its_place() {
        let mut d = Dock { hsv: [0.6, 0.8, 0.9], ..Default::default() };
        d.follow([0, 0, 0]);
        assert_eq!(d.hsv, [0.6, 0.8, 0.0]);
        d.follow([128, 128, 128]);
        assert_eq!((d.hsv[0], d.hsv[1]), (0.6, 0.0));
        d.follow([0, 255, 0]);
        assert!((d.hsv[0] - 1.0 / 3.0).abs() < 1e-5);
    }
}
