//! Clean up (29 Nov 2026, to save space, like Echo's Tidy up). Library > "Clean up" lists, like Echo's Tidy up:
//! - the same picture more than once: pictures that match pixel for pixel, the newest is kept, the others are ticked;
//! - a capture saved more than once: every save is a new file, the older saves are listed (not ticked - they can
//!   hold an earlier version the user wants);
//! - the biggest pictures: the top 10 over 3 MB (not ticked).
//! A picture shows in one list only, the first that takes it. Game screenshots are never listed (Steam's / the user's
//! own folders - Lasso only shows them). Shared pictures are listed but never ticked (deleting stops their link).
//! Deleting = to the trash, the Library's own delete (windows_ui.rs).
//!
//! "The same picture": two tile thumbnails (export::tile_thumb, ~420 px) that hardly differ are only a candidate - a
//! changed number or a short word is gone at that size. A candidate counts when the two pictures at their full size
//! have the same size and the same pixels (`fingerprint`). One pixel off = it only "looks alike", and is never ticked.
use crate::shapes::Pic;
use std::path::PathBuf;

/// one picture the Library shows (game screenshots left out by the caller)
#[derive(Clone, Debug)]
pub struct Entry {
    /// the Library's key: a capture's id, or a file's path
    pub key: String,
    pub lib: bool,
    pub created: i64,
    /// bytes on disk: a capture = its folder + the files it was saved as
    pub size: u64,
    pub shared: bool,
    /// a capture's saves that still exist, oldest first
    pub saves: Vec<PathBuf>,
}

/// what the clean-up found (indexes into the entries)
#[derive(Debug, Default)]
pub struct Found {
    /// pixel for pixel the same; newest first, the first one is kept
    pub dups: Vec<Vec<usize>>,
    /// (capture, its older saves)
    pub saves: Vec<(usize, Vec<PathBuf>)>,
    /// pictures that look alike but aren't the same (a burst of game shots, one scene twice, a picture and its JPEG),
    /// newest first
    pub alike: Vec<Vec<usize>>,
    /// biggest first
    pub big: Vec<usize>,
}

pub const BIG_MIN: u64 = 3 * 1024 * 1024;
const BIG_MAX: usize = 10;

/// a 16x16 difference hash (256 bits) + the thumbnail's shape + a small grey copy to confirm with
pub struct Look {
    pub hash: [u64; 4],
    pub aspect: f32,
    pub grey: Vec<u8>,
    pub gw: u32,
    pub gh: u32,
}

/// the look of a thumbnail (premultiplied RGBA, as export::decode gives)
pub fn look(p: &Pic) -> Look {
    let img = image::RgbaImage::from_raw(p.w, p.h, p.px.clone()).unwrap_or_default();
    let lum = |px: &image::Rgba<u8>| (px[0] as u32 * 299 + px[1] as u32 * 587 + px[2] as u32 * 114) / 1000;
    let small = image::imageops::resize(&img, 17, 16, image::imageops::FilterType::Triangle);
    let mut hash = [0u64; 4];
    let mut bit = 0;
    for y in 0..16 {
        for x in 0..16 {
            if lum(small.get_pixel(x, y)) > lum(small.get_pixel(x + 1, y)) {
                hash[bit / 64] |= 1 << (bit % 64);
            }
            bit += 1;
        }
    }
    // the confirm copy: 200 px wide keeps a line of text visible as a difference
    let gw = p.w.clamp(1, 200);
    let gh = ((p.h as f32 * gw as f32 / p.w.max(1) as f32).round() as u32).max(1);
    let g = image::imageops::resize(&img, gw, gh, image::imageops::FilterType::Triangle);
    let grey = g.pixels().map(|px| lum(px) as u8).collect();
    Look { hash, aspect: p.w as f32 / p.h.max(1) as f32, grey, gw, gh }
}

fn dist(a: &[u64; 4], b: &[u64; 4]) -> u32 {
    a.iter().zip(b).map(|(x, y)| (x ^ y).count_ones()).sum()
}

/// maybe the same picture? (same shape, close hash, and at most 0.3 % of the small grey pixels differ clearly - only
/// worth opening both at full size then)
pub fn near(a: &Look, b: &Look) -> bool {
    if (a.aspect - b.aspect).abs() / a.aspect.max(b.aspect) > 0.02 || dist(&a.hash, &b.hash) > 10 {
        return false;
    }
    if (a.gw, a.gh) != (b.gw, b.gh) {
        return false;
    }
    let off = a.grey.iter().zip(&b.grey).filter(|(x, y)| (**x as i32 - **y as i32).abs() > 28).count();
    off * 1000 <= a.grey.len() * 3
}

/// a picture at its full size as one number: the same number = the same size and the same pixels
pub fn fingerprint(p: &Pic) -> u128 {
    number(&(p.w, p.h), &p.px)
}

/// a picture file's number. A moving one (animated PNG / WebP) goes by its bytes: its first frame says nothing about
/// the others.
pub fn file_fingerprint(bytes: &[u8]) -> Option<u128> {
    let head = &bytes[..bytes.len().min(4096)];
    if head.windows(4).any(|w| w == b"acTL" || w == b"ANIM") {
        return Some(number(&"moving", bytes));
    }
    crate::export::decode(bytes).ok().map(|p| fingerprint(&p))
}

fn number(what: &impl std::hash::Hash, bytes: &[u8]) -> u128 {
    use std::hash::{Hash, Hasher};
    let half = |salt: u64| {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        salt.hash(&mut h);
        what.hash(&mut h);
        h.write(bytes);
        h.finish() as u128
    };
    half(1) << 64 | half(2)
}

/// look alike? (same shape, a close hash - but not the same picture)
pub fn alike(a: &Look, b: &Look) -> bool {
    (a.aspect - b.aspect).abs() / a.aspect.max(b.aspect) <= 0.02 && dist(&a.hash, &b.hash) <= ALIKE_BITS
}
const ALIKE_BITS: u32 = 28;

/// sort the entries into the lists. `looks[i]` = entry i's look (None = no thumbnail, never a duplicate); `full(i)` =
/// the fingerprint of entry i at its full size (None = can't be opened, never a duplicate). It is slow, so it's asked
/// for at most once for a picture, and only for those with a near one.
pub fn sort_out(entries: &[Entry], looks: &[Option<Look>], mut full: impl FnMut(usize) -> Option<u128>) -> Found {
    let n = entries.len();
    let mut seen: Vec<Option<Option<u128>>> = vec![None; n];
    let mut print = |i: usize| *seen[i].get_or_insert_with(|| full(i));
    // groups of the same picture (union of every matching pair)
    let mut parent: Vec<usize> = (0..n).collect();
    fn root(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    for i in 0..n {
        let Some(a) = &looks[i] else { continue };
        for j in i + 1..n {
            let Some(b) = &looks[j] else { continue };
            if near(a, b) && print(i).is_some_and(|x| print(j) == Some(x)) {
                let (ri, rj) = (root(&mut parent, i), root(&mut parent, j));
                if ri != rj {
                    parent[ri] = rj;
                }
            }
        }
    }
    let mut by: std::collections::HashMap<usize, Vec<usize>> = Default::default();
    for i in 0..n {
        let r = root(&mut parent, i);
        by.entry(r).or_default().push(i);
    }
    let mut dups: Vec<Vec<usize>> = by.into_values().filter(|g| g.len() > 1).collect();
    for g in &mut dups {
        g.sort_by(|a, b| entries[*b].created.cmp(&entries[*a].created));
    }
    dups.sort_by(|a, b| entries[b[0]].created.cmp(&entries[a[0]].created));
    let mut used: std::collections::HashSet<usize> = dups.iter().flatten().copied().collect();
    let saves: Vec<(usize, Vec<PathBuf>)> = (0..n)
        .filter(|i| !used.contains(i) && entries[*i].lib && entries[*i].saves.len() > 1)
        .map(|i| (i, entries[i].saves[..entries[i].saves.len() - 1].to_vec()))
        .collect();
    used.extend(saves.iter().map(|(i, _)| *i));
    // look-alikes among the rest: each picture joins the group of the first one it looks like
    let mut alike_g: Vec<Vec<usize>> = vec![];
    let mut in_g = vec![false; n];
    for i in 0..n {
        let Some(a) = looks[i].as_ref().filter(|_| !used.contains(&i) && !in_g[i]) else { continue };
        let mut g = vec![i];
        for j in i + 1..n {
            if used.contains(&j) || in_g[j] {
                continue;
            }
            if looks[j].as_ref().is_some_and(|b| alike(a, b)) {
                g.push(j);
                in_g[j] = true;
            }
        }
        if g.len() > 1 {
            in_g[i] = true;
            g.sort_by(|a, b| entries[*b].created.cmp(&entries[*a].created));
            alike_g.push(g);
        }
    }
    alike_g.sort_by(|a, b| entries[b[0]].created.cmp(&entries[a[0]].created));
    used.extend(alike_g.iter().flatten().copied());
    let mut big: Vec<usize> = (0..n).filter(|i| !used.contains(i) && entries[*i].size >= BIG_MIN).collect();
    big.sort_by(|a, b| entries[*b].size.cmp(&entries[*a].size));
    big.truncate(BIG_MAX);
    Found { dups, saves, alike: alike_g, big }
}

/// bytes a folder takes (a capture: screen.png, thumb, pasted pictures, state.json)
pub fn dir_size(d: &std::path::Path) -> u64 {
    std::fs::read_dir(d).map(|rd| rd.flatten().filter_map(|e| e.metadata().ok()).filter(|m| m.is_file()).map(|m| m.len()).sum()).unwrap_or(0)
}

/// "41 MB" / "820 KB"
pub fn size_label(b: u64) -> String {
    let mb = b as f64 / 1048576.0;
    if mb >= 1024.0 {
        format!("{:.1} GB", mb / 1024.0)
    } else if mb >= 10.0 {
        format!("{mb:.0} MB")
    } else if mb >= 1.0 {
        format!("{mb:.1} MB")
    } else {
        format!("{} KB", (b / 1024).max(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pic(w: u32, h: u32, f: impl Fn(u32, u32) -> u8) -> Pic {
        let mut px = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                let v = f(x, y);
                px.extend_from_slice(&[v, v, v, 255]);
            }
        }
        Pic { w, h, px }
    }

    fn entry(key: &str, created: i64, size: u64) -> Entry {
        Entry { key: key.into(), lib: true, created, size, shared: false, saves: vec![] }
    }

    #[test]
    fn a_near_picture_is_found_and_a_new_chat_line_is_not() {
        let base = |x: u32, y: u32| ((x * 3 + y * 5) % 256) as u8;
        let a = pic(420, 262, base);
        // the same picture saved again (a slightly different encoder: every pixel one step off)
        let b = pic(420, 262, |x, y| base(x, y).saturating_add(1));
        // the same window with one new line of text (a dark bar 300 x 8 px)
        let c = pic(420, 262, |x, y| if (60..360).contains(&x) && (200..208).contains(&y) { 0 } else { base(x, y) });
        // another shape
        let d = pic(262, 420, base);
        let (la, lb, lc, ld) = (look(&a), look(&b), look(&c), look(&d));
        assert!(near(&la, &lb));
        assert!(!near(&la, &lc), "a new line of text is a new picture");
        assert!(!near(&la, &ld));
    }

    #[test]
    fn lists_keep_the_newest_and_each_picture_shows_once() {
        let base = |x: u32, y: u32| ((x * 7 + y * 2) % 256) as u8;
        let other = |x: u32, y: u32| ((x * x + y * 13) % 256) as u8;
        let mut e = vec![entry("old", 100, 5 << 20), entry("new", 200, 5 << 20), entry("big", 50, 9 << 20), entry("saved", 60, 1 << 20), entry("small", 70, 1 << 20)];
        e[3].saves = vec!["/a.png".into(), "/b.png".into(), "/c.png".into()];
        let looks = vec![Some(look(&pic(420, 262, base))), Some(look(&pic(420, 262, base))), Some(look(&pic(420, 262, other))), None, None];
        let f = sort_out(&e, &looks, |i| [Some(1), Some(1), Some(2), None, None][i]);
        assert_eq!(f.dups, vec![vec![1, 0]], "newest first = kept");
        assert_eq!(f.saves, vec![(3, vec![PathBuf::from("/a.png"), PathBuf::from("/b.png")])]);
        assert_eq!(f.big, vec![2], "the duplicates aren't listed again as big");
    }

    /// a full-size shot: a window with lines of text, `extra` painted on it
    fn shot(extra: impl Fn(u32, u32) -> Option<u8>) -> Pic {
        pic(1920, 1080, |x, y| extra(x, y).unwrap_or(if y % 24 < 10 && (x / 7 + y / 24) % 3 == 0 { 220 } else { 30 + (x / 40) as u8 }))
    }

    #[test]
    fn only_the_very_same_pixels_are_the_same_picture() {
        // the two shots a thumbnail can't tell apart: one number changed (12 x 14 px of 1920 x 1080)
        let a = shot(|_, _| None);
        let b = shot(|x, y| ((900..912).contains(&x) && (500..514).contains(&y)).then_some(255));
        let one = shot(|x, y| (x == 5 && y == 5).then_some(31));
        let again = shot(|_, _| None);
        let pics = [&a, &b, &one, &again];
        let looks: Vec<Option<Look>> = pics.iter().map(|p| Some(look(&crate::export::tile_thumb(p)))).collect();
        assert!(near(looks[0].as_ref().unwrap(), looks[1].as_ref().unwrap()), "near on the thumbnail - the case this is about");
        let e = vec![entry("a", 100, 1), entry("b", 200, 1), entry("one", 300, 1), entry("again", 400, 1)];
        let mut asked = vec![0; 4];
        let f = sort_out(&e, &looks, |i| {
            asked[i] += 1;
            Some(fingerprint(pics[i]))
        });
        assert_eq!(f.dups, vec![vec![3, 0]], "only the true double, newest first");
        assert_eq!(f.alike, vec![vec![2, 1]], "the changed ones only look alike");
        assert!(asked.iter().all(|n| *n <= 1), "each picture is opened once");
        // a picture that can't be opened is never a double
        assert!(sort_out(&e, &looks, |_| None).dups.is_empty());
    }

    #[test]
    fn a_file_matches_by_its_pixels_not_its_bytes() {
        let p = shot(|_, _| None);
        let (fast, small) = (crate::export::png(&p, true), crate::export::png(&p, false));
        assert_eq!(file_fingerprint(&fast), Some(fingerprint(&p)));
        assert_eq!(file_fingerprint(&small), Some(fingerprint(&p)), "another packing of the same pixels");
        // a JPEG of it isn't the same pixels: it only looks alike
        assert_ne!(file_fingerprint(&crate::export::jpeg(&p, 92)), Some(fingerprint(&p)));
        // a moving picture goes by its bytes
        let mut moving = fast.clone();
        moving.splice(33..33, *b"\0\0\0\x08acTL\0\0\0\x02\0\0\0\0\0\0\0\0");
        assert!(file_fingerprint(&moving).is_some_and(|x| x != fingerprint(&p)));
        assert_eq!(file_fingerprint(b"not a picture"), None);
    }

    #[test]
    fn sizes_read_plainly() {
        assert_eq!(size_label(500), "1 KB");
        assert_eq!(size_label(3 * 1048576 + 300_000), "3.3 MB");
        assert_eq!(size_label(41 * 1048576), "41 MB");
        assert_eq!(size_label(3 * 1073741824), "3.0 GB");
    }
}
