//! What the colour picker copies: #rrggbb, rgb(r, g, b) or hsl(h, s%, l%) (Settings > Saving & copying,
//! config `colour_format` = hex / rgb / hsl).

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fmt {
    #[default]
    Hex,
    Rgb,
    Hsl,
}

impl Fmt {
    pub fn from_cfg(v: &str) -> Fmt {
        match v.trim() {
            "rgb" => Fmt::Rgb,
            "hsl" => Fmt::Hsl,
            _ => Fmt::Hex,
        }
    }
}

/// The colour as text in that format
pub fn text(c: [u8; 3], f: Fmt) -> String {
    match f {
        Fmt::Hex => format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]),
        Fmt::Rgb => format!("rgb({}, {}, {})", c[0], c[1], c[2]),
        Fmt::Hsl => {
            let (h, s, l) = hsl(c);
            format!("hsl({h}, {s}%, {l}%)")
        }
    }
}

/// (hue 0-359, saturation %, lightness %), rounded like colour pickers in browsers show them
fn hsl(c: [u8; 3]) -> (u32, u32, u32) {
    let [r, g, b] = c.map(|v| v as f64 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let d = max - min;
    if d == 0.0 {
        return (0, 0, (l * 100.0).round() as u32);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if max == r {
        60.0 * (((g - b) / d).rem_euclid(6.0))
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    ((h.round() as u32) % 360, (s * 100.0).round() as u32, (l * 100.0).round() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_formats() {
        let teal = [0x14, 0xa3, 0x8b];
        assert_eq!(text(teal, Fmt::Hex), "#14a38b");
        assert_eq!(text(teal, Fmt::Rgb), "rgb(20, 163, 139)");
        assert_eq!(text(teal, Fmt::Hsl), "hsl(170, 78%, 36%)");
        assert_eq!(text([255, 0, 0], Fmt::Hsl), "hsl(0, 100%, 50%)");
        assert_eq!(text([0, 0, 255], Fmt::Hsl), "hsl(240, 100%, 50%)");
        assert_eq!(text([255, 0, 255], Fmt::Hsl), "hsl(300, 100%, 50%)");
        // greys have no hue
        assert_eq!(text([128, 128, 128], Fmt::Hsl), "hsl(0, 0%, 50%)");
        assert_eq!(text([0, 0, 0], Fmt::Hsl), "hsl(0, 0%, 0%)");
        assert_eq!(text([255, 255, 255], Fmt::Hsl), "hsl(0, 0%, 100%)");
    }

    #[test]
    fn config_values() {
        assert_eq!(Fmt::from_cfg("rgb"), Fmt::Rgb);
        assert_eq!(Fmt::from_cfg("hsl"), Fmt::Hsl);
        assert_eq!(Fmt::from_cfg(""), Fmt::Hex);
        assert_eq!(Fmt::from_cfg("nonsense"), Fmt::Hex);
    }
}
