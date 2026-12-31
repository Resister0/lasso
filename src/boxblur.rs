//! The Blur tool's three box passes each way over RGBA pixels, in bands on every core.
//!
//! The columns are summed a whole row at a time: going down one column after another misses the cache on every pixel,
//! and a blur dragged over the whole screen took longer than a screen frame many times over (20 Dec 2026).

/// Below this many pixels one thread is quicker than starting more
const ONE_THREAD: usize = 60_000;

/// Blurs `px` (w x h, RGBA) in place: three box passes of radius `r` each way, the edge pixels repeated outside.
pub fn blur3(px: &mut [u8], w: usize, h: usize, r: usize) {
    if w == 0 || h == 0 || r == 0 {
        return;
    }
    let n = if w * h < ONE_THREAD { 1 } else { std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 8) };
    let band = h.div_ceil(n);
    let div = Div::new(2 * r as u32 + 1);
    let mut tmp = vec![0u8; px.len()];
    for _ in 0..3 {
        bands(px, &mut tmp, w, band, |src, out, y0| {
            for (k, o) in out.chunks_exact_mut(w * 4).enumerate() {
                let y = y0 + k;
                row(&src[y * w * 4..(y + 1) * w * 4], o, w, r, div);
            }
        });
        bands(&tmp, px, w, band, |src, out, y0| columns(src, out, w, h, r, y0, div));
    }
}

fn bands(src: &[u8], dst: &mut [u8], w: usize, band: usize, f: impl Fn(&[u8], &mut [u8], usize) + Sync) {
    if dst.len() <= band * w * 4 {
        return f(src, dst, 0);
    }
    std::thread::scope(|s| {
        for (i, out) in dst.chunks_mut(band * w * 4).enumerate() {
            let f = &f;
            s.spawn(move || f(src, out, i * band));
        }
    });
}

/// Whole-number division by the window's width as one multiplication (the same result for every possible sum)
#[derive(Clone, Copy)]
struct Div {
    by: u32,
    mul: u64,
}

impl Div {
    fn new(by: u32) -> Div {
        // exact while sum * by * by < 2^32, with sum <= 255 * by: up to a window of 255
        Div { by, mul: if by <= 255 { (1u64 << 32).div_ceil(by as u64) } else { 0 } }
    }
    #[inline(always)]
    fn go(self, sum: u32) -> u8 {
        if self.mul != 0 {
            ((sum as u64 * self.mul) >> 32) as u8
        } else {
            (sum / self.by) as u8
        }
    }
}

fn row(src: &[u8], dst: &mut [u8], w: usize, r: usize, div: Div) {
    let mut acc = [0u32; 4];
    for k in 0..=2 * r {
        let p = k.saturating_sub(r).min(w - 1) * 4;
        for c in 0..4 {
            acc[c] += src[p + c] as u32;
        }
    }
    for x in 0..w {
        let (o, i) = (x.saturating_sub(r) * 4, (x + r + 1).min(w - 1) * 4);
        for c in 0..4 {
            dst[x * 4 + c] = div.go(acc[c]);
            acc[c] = acc[c] + src[i + c] as u32 - src[o + c] as u32;
        }
    }
}

/// The rows `y0..` of the column pass: one running sum per column and channel
fn columns(src: &[u8], out: &mut [u8], w: usize, h: usize, r: usize, y0: usize, div: Div) {
    let n = w * 4;
    let line = |y: usize| &src[y * n..(y + 1) * n];
    let mut acc = vec![0u32; n];
    for k in 0..=2 * r {
        for (a, v) in acc.iter_mut().zip(line((y0 + k).saturating_sub(r).min(h - 1))) {
            *a += *v as u32;
        }
    }
    for (k, d) in out.chunks_exact_mut(n).enumerate() {
        let y = y0 + k;
        let (o, i) = (line(y.saturating_sub(r)), line((y + r + 1).min(h - 1)));
        for (((d, a), o), i) in d.iter_mut().zip(acc.iter_mut()).zip(o).zip(i) {
            *d = div.go(*a);
            *a = *a + *i as u32 - *o as u32;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// the plain way, pixel by pixel: what every picture was blurred with before
    fn box_pass(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize, horiz: bool) {
        let (n, lines) = if horiz { (w, h) } else { (h, w) };
        let idx = |line: usize, i: usize| -> usize { if horiz { (line * w + i) * 4 } else { (i * w + line) * 4 } };
        let win = (2 * r + 1) as u32;
        for line in 0..lines {
            let mut acc = [0u32; 4];
            // window [-r, r] with clamped edges
            for k in 0..=2 * r {
                let i = (k as isize - r as isize).clamp(0, n as isize - 1) as usize;
                let p = idx(line, i);
                for c in 0..4 {
                    acc[c] += src[p + c] as u32;
                }
            }
            for i in 0..n {
                let p = idx(line, i);
                for c in 0..4 {
                    dst[p + c] = (acc[c] / win) as u8;
                }
                let out_i = (i as isize - r as isize).clamp(0, n as isize - 1) as usize;
                let in_i = (i as isize + r as isize + 1).clamp(0, n as isize - 1) as usize;
                let (po, pi) = (idx(line, out_i), idx(line, in_i));
                for c in 0..4 {
                    acc[c] = acc[c] + src[pi + c] as u32 - src[po + c] as u32;
                }
            }
        }
    }

    /// the quick way gives the same pixels as the plain one: saved pictures don't change, and nothing hidden shows
    #[test]
    fn same_pixels_as_the_plain_blur() {
        for (w, h, r) in [(1, 1, 4), (7, 5, 4), (40, 3, 12), (3, 90, 40), (333, 260, 10), (301, 300, 40), (64, 1100, 4)] {
            let px: Vec<u8> = (0..w * h * 4).map(|i| ((i * 7919 + i / 13 * 31) % 256) as u8).collect();
            let (mut a, mut t) = (px.clone(), vec![0u8; px.len()]);
            for _ in 0..3 {
                box_pass(&a, &mut t, w, h, r, true);
                box_pass(&t, &mut a, w, h, r, false);
            }
            let mut b = px;
            blur3(&mut b, w, h, r);
            assert!(a == b, "{w} x {h}, radius {r}");
        }
    }

    #[test]
    fn division_is_exact() {
        for by in (3..=255).step_by(2) {
            let d = Div::new(by);
            for sum in 0..=255 * by {
                assert_eq!(d.go(sum), (sum / by) as u8);
            }
        }
    }
}
