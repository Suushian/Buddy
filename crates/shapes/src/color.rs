//! Colours: the accent taken from a cover image and the glass palettes built from it.

/// A colour with straight (non-premultiplied) channels in `0.0..=1.0`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

/// An opaque colour from a `0xRRGGBB` value.
pub const fn rgb(hex: u32) -> Color {
    Color {
        r: ((hex >> 16) & 255) as f32 / 255.0,
        g: ((hex >> 8) & 255) as f32 / 255.0,
        b: (hex & 255) as f32 / 255.0,
        a: 1.0,
    }
}

impl Color {
    pub const WHITE: Color = rgb(0xffffff);
    pub const BLACK: Color = rgb(0x000000);

    /// The same colour with another opacity.
    pub const fn alpha(self, a: f32) -> Color {
        Color { a, ..self }
    }

    /// Linear blend towards `other`: `t = 0` is `self`, `t = 1` is `other`.
    pub fn mix(self, other: Color, t: f32) -> Color {
        let m = |a: f32, b: f32| a + (b - a) * t;
        Color {
            r: m(self.r, other.r),
            g: m(self.g, other.g),
            b: m(self.b, other.b),
            a: m(self.a, other.a),
        }
    }

    /// Relative luminance for WCAG contrast, from the sRGB channels.
    pub fn luminance(self) -> f32 {
        let f = |c: f32| {
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * f(self.r) + 0.7152 * f(self.g) + 0.0722 * f(self.b)
    }

    /// WCAG contrast ratio against `other`, from 1.0 (same) to 21.0 (black on white).
    pub fn contrast(self, other: Color) -> f32 {
        let (a, b) = (self.luminance(), other.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// Hue in degrees (`0..360`), saturation and lightness in `0.0..=1.0`.
    pub fn hsl(self) -> (f32, f32, f32) {
        let max = self.r.max(self.g).max(self.b);
        let min = self.r.min(self.g).min(self.b);
        let l = (max + min) / 2.0;
        let d = max - min;
        if d < 1e-5 {
            return (0.0, 0.0, l);
        }
        let s = d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-5);
        let h = if max == self.r {
            ((self.g - self.b) / d).rem_euclid(6.0)
        } else if max == self.g {
            (self.b - self.r) / d + 2.0
        } else {
            (self.r - self.g) / d + 4.0
        };
        (h * 60.0, s.min(1.0), l)
    }

    /// An opaque colour from hue in degrees and saturation and lightness in `0.0..=1.0`.
    pub fn from_hsl(h: f32, s: f32, l: f32) -> Color {
        let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
        let hp = h.rem_euclid(360.0) / 60.0;
        let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
        let (r, g, b) = match hp as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let m = l - c / 2.0;
        Color {
            r: r + m,
            g: g + m,
            b: b + m,
            a: 1.0,
        }
    }

    /// Lower-case `#rrggbb`, without alpha.
    pub fn hex(self) -> String {
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("#{:02x}{:02x}{:02x}", q(self.r), q(self.g), q(self.b))
    }

    /// Parses `#rrggbb` or `rrggbb`.
    pub fn parse(s: &str) -> Option<Color> {
        let h = s.trim().trim_start_matches('#');
        if h.len() != 6 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        u32::from_str_radix(h, 16).ok().map(rgb)
    }
}

/// The hue covering the most of a cover image, weighted towards colours that read as colours.
///
/// `rgba` is 4 bytes per pixel, row-major, as decoded from the artwork. Returns `None` for an
/// image that is grey or empty.
pub fn accent(rgba: &[u8]) -> Option<Color> {
    const BINS: usize = 36;
    let mut weight = [0f32; BINS];
    let mut sum = [(0f32, 0f32, 0f32); BINS];
    let mut opaque = 0f32;
    for p in rgba.chunks_exact(4).filter(|p| p[3] > 128) {
        let c = Color {
            r: p[0] as f32 / 255.0,
            g: p[1] as f32 / 255.0,
            b: p[2] as f32 / 255.0,
            a: 1.0,
        };
        let (h, s, l) = c.hsl();
        opaque += 1.0;
        // Vivid mid-tones count most; near-greys and near-black/white barely do.
        let k = s * (1.0 - (2.0 * l - 1.0).abs()).powf(0.7);
        if k < 0.06 {
            continue;
        }
        let i = (h / 10.0) as usize % BINS;
        weight[i] += k;
        sum[i].0 += c.r * k;
        sum[i].1 += c.g * k;
        sum[i].2 += c.b * k;
    }
    // A hue shares its neighbours' weight a little, so a split peak still wins.
    let smooth =
        |i: usize| weight[i] + 0.6 * (weight[(i + 1) % BINS] + weight[(i + BINS - 1) % BINS]);
    let best = (0..BINS).max_by(|&a, &b| smooth(a).total_cmp(&smooth(b)))?;
    if weight[best] == 0.0 || weight[best] < opaque * 0.004 {
        return None;
    }
    let w = weight[best];
    let mean = Color {
        r: sum[best].0 / w,
        g: sum[best].1 / w,
        b: sum[best].2 / w,
        a: 1.0,
    };
    Some(vivid(mean))
}

/// The same hue, in the range where it works as an accent on dark and light glass.
pub fn vivid(c: Color) -> Color {
    let (h, s, l) = c.hsl();
    readable(Color::from_hsl(h, s.clamp(0.55, 0.85), l.clamp(0.58, 0.68)))
}

/// Lighter where it would be lost on dark glass; a grey stays grey.
pub fn readable(mut out: Color) -> Color {
    // Blues and violets look darker than their lightness says.
    for _ in 0..16 {
        if out.contrast(rgb(0x131318)) >= 5.0 {
            break;
        }
        out = out.mix(Color::WHITE, 0.08);
    }
    out
}

/// The glass palette derived from the cover accent. Every colour the island draws comes from
/// here, so a change of track is a change of one value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub dark: bool,
    /// Primary text.
    pub text: Color,
    /// Secondary text (artist, date).
    pub dim: Color,
    /// Tertiary text and icons.
    pub faint: Color,
    /// Subtle chip behind a control or label.
    pub card: Color,
    /// The unfilled part of the progress bar and the wave.
    pub track: Color,
    /// Fill of an active control.
    pub raised: Color,
    /// Divider lines.
    pub line: Color,
    pub accent: Color,
    /// Text or icon drawn on top of `accent`.
    pub on_accent: Color,
    /// Glass tint, top and bottom.
    pub tint: (Color, Color),
    /// Opaque fallback when transparency effects are off.
    pub solid: Color,
    /// Border of the glass, top and bottom.
    pub rim: (Color, Color),
}

impl Palette {
    /// Builds a palette for dark or light glass from the cover accent and a tint `strength`.
    pub fn new(dark: bool, accent: Color, strength: f32) -> Self {
        let (h, _, _) = accent.hsl();
        let strength = strength.clamp(0.3, 0.95);
        let on_accent = if accent.contrast(rgb(0x101014)) >= accent.contrast(Color::WHITE) {
            rgb(0x101014)
        } else {
            Color::WHITE
        };
        if dark {
            let base = Color::from_hsl(h, 0.16, 0.075);
            let deep = Color::from_hsl(h, 0.20, 0.055);
            Self {
                dark,
                text: rgb(0xf6f6f8),
                dim: Color::WHITE.alpha(0.66),
                faint: Color::WHITE.alpha(0.48),
                card: Color::WHITE.alpha(0.065),
                track: Color::WHITE.alpha(0.12),
                raised: Color::WHITE.alpha(0.17),
                line: Color::WHITE.alpha(0.09),
                accent,
                on_accent,
                tint: (
                    base.alpha(strength),
                    deep.alpha((strength + 0.08).min(0.97)),
                ),
                solid: Color::from_hsl(h, 0.10, 0.09),
                rim: (Color::WHITE.alpha(0.16), Color::WHITE.alpha(0.048)),
            }
        } else {
            // White glass needs more body than black, or a dark wallpaper makes it look dirty.
            let strength = 1.0 - (1.0 - strength) * 0.62;
            let base = Color::from_hsl(h, 0.30, 0.97);
            let mut accent = accent;
            while accent.contrast(Color::WHITE) < 4.5 {
                accent = accent.mix(Color::BLACK, 0.06);
            }
            Self {
                dark,
                text: rgb(0x16161a),
                dim: Color::BLACK.alpha(0.68),
                faint: Color::BLACK.alpha(0.56),
                card: Color::WHITE.alpha(0.46),
                track: Color::BLACK.alpha(0.08),
                raised: Color::WHITE.alpha(0.88),
                line: Color::BLACK.alpha(0.08),
                accent,
                on_accent: Color::WHITE,
                tint: (
                    base.alpha(strength),
                    base.mix(Color::from_hsl(h, 0.35, 0.9), 0.6)
                        .alpha((strength + 0.06).min(0.97)),
                ),
                solid: Color::from_hsl(h, 0.16, 0.95),
                rim: (Color::WHITE.alpha(0.7), Color::WHITE.alpha(0.21)),
            }
        }
    }

    /// The palette of the neutral island (no cover): the other palette's values with a calm
    /// blue-grey accent.
    pub fn neutral(dark: bool) -> Self {
        Self::new(dark, rgb(0x6b8cff), 0.62)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_and_parse_round_trip() {
        for c in [0x000000, 0xffffff, 0x2f7cf6, 0x10ff80, 0xd76689] {
            assert_eq!(rgb(c).hex(), format!("#{c:06x}"));
            assert_eq!(Color::parse(&format!("#{c:06x}")), Some(rgb(c)));
            assert_eq!(Color::parse(&format!("{c:06x}")), Some(rgb(c)));
        }
        assert_eq!(Color::parse("#fff"), None);
        assert_eq!(Color::parse("nothex"), None);
        assert_eq!(Color::parse("#gggggg"), None);
        assert_eq!(Color::parse("#+12345"), None);
    }

    #[test]
    fn hsl_round_trips() {
        for c in [0x336699, 0xffcc00, 0x10ff80, 0x7f7f7f, 0xd76689] {
            let (h, s, l) = rgb(c).hsl();
            assert_eq!(Color::from_hsl(h, s, l).hex(), rgb(c).hex(), "{c:06x}");
        }
    }

    #[test]
    fn hsl_known_values() {
        let (h, s, l) = rgb(0x2f7cf6).hsl();
        assert!((h - 217.0).abs() < 0.5, "{h}");
        assert!((s - 0.92).abs() < 0.01, "{s}");
        assert!((l - 0.57).abs() < 0.01, "{l}");
        assert_eq!(rgb(0x7f7f7f).hsl(), (0.0, 0.0, 0x7f as f32 / 255.0));
    }

    #[test]
    fn mix_reaches_both_ends() {
        let a = rgb(0x000000);
        let b = rgb(0xffffff);
        assert_eq!(a.mix(b, 0.0), a);
        assert_eq!(a.mix(b, 1.0), b);
        let mid = a.mix(b, 0.5);
        assert!((mid.r - 0.5).abs() < 1e-6 && mid.a == 1.0);
    }

    #[test]
    fn black_on_white_has_the_highest_contrast() {
        assert!((Color::WHITE.contrast(Color::BLACK) - 21.0).abs() < 0.01);
        assert!((Color::WHITE.contrast(Color::WHITE) - 1.0).abs() < 1e-4);
        assert!(Color::WHITE.contrast(rgb(0x808080)) > 3.0);
    }

    #[test]
    fn a_dull_colour_becomes_readable_and_keeps_its_hue() {
        let c = readable(rgb(0x7b797d));
        assert!(c.contrast(rgb(0x131318)) >= 5.0);
        assert!(c.hsl().1 < 0.1, "grey stays grey");
        assert!(readable(Color::BLACK).contrast(rgb(0x131318)) >= 5.0);
        assert_eq!(readable(Color::WHITE), Color::WHITE);
    }

    #[test]
    fn accent_follows_the_image() {
        let img =
            |hex: u32, n: usize| [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8, 255].repeat(n);
        let mut px = img(0x808080, 600);
        px.extend(img(0xd05070, 300));
        px.extend(img(0x3060c0, 100));
        let (h, ..) = accent(&px).unwrap().hsl();
        assert!(!(20.0..=330.0).contains(&h), "{h}");
        assert_eq!(accent(&img(0x404040, 100)), None);
        assert_eq!(accent(&[]), None);
    }

    #[test]
    fn accent_ignores_transparent_pixels() {
        let mut px = [0u8, 0, 0, 0].repeat(100);
        px.extend([0xf0, 0x30, 0x60, 255].repeat(10));
        let c = accent(&px).unwrap();
        let (h, ..) = c.hsl();
        assert!(!(20.0..=320.0).contains(&h), "pink hue expected, got {h}");
    }

    #[test]
    fn accent_takes_the_dominant_hue() {
        let img =
            |hex: u32, n: usize| [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8, 255].repeat(n);
        let mut px = img(0x30c060, 800);
        px.extend(img(0xe0b020, 200));
        let (h, ..) = accent(&px).unwrap().hsl();
        assert!((h - 138.0).abs() < 18.0, "green expected, got {h}");
    }

    /// WCAG AA for small text, on panels without glass and on what lies on them.
    #[test]
    fn small_grey_text_is_readable() {
        for h in (0..360).step_by(15) {
            for dark in [true, false] {
                let p = Palette::new(dark, vivid(Color::from_hsl(h as f32, 0.9, 0.4)), 0.7);
                let on = |c: Color, below: Color| below.mix(c.alpha(1.0), c.a);
                for below in [p.solid, on(p.card, p.solid)] {
                    let (dim, faint) = (
                        on(p.dim, below).contrast(below),
                        on(p.faint, below).contrast(below),
                    );
                    assert!(faint >= 4.5, "hue {h} dark {dark}: {faint}");
                    assert!(
                        dim >= faint * 1.4,
                        "the two greys can be told apart: {dim} {faint}"
                    );
                }
            }
        }
    }

    #[test]
    fn text_is_readable_on_every_accent() {
        for h in (0..360).step_by(15) {
            for dark in [true, false] {
                let p = Palette::new(dark, vivid(Color::from_hsl(h as f32, 0.9, 0.4)), 0.7);
                assert!(p.text.contrast(p.solid) > 7.0, "hue {h} dark {dark}");
                assert!(
                    p.on_accent.contrast(p.accent) > 3.0,
                    "hue {h} dark {dark}: {}",
                    p.on_accent.contrast(p.accent)
                );
            }
        }
    }

    #[test]
    fn palette_alpha_and_ordering() {
        for dark in [true, false] {
            let p = Palette::neutral(dark);
            assert_eq!(p.dark, dark);
            let (top, bottom) = p.tint;
            assert!((0.3..=0.97).contains(&top.a), "{}", top.a);
            assert!((top.a..=0.97).contains(&bottom.a), "{} {}", top.a, bottom.a);
            assert_eq!(p.solid.a, 1.0);
            assert!(p.rim.0.a > p.rim.1.a, "the top rim catches more light");
            assert!(p.accent.contrast(p.solid) >= 3.0);
        }
    }

    #[test]
    fn palette_strength_is_clamped() {
        let a = Palette::new(true, rgb(0x6b8cff), 0.0);
        let b = Palette::new(true, rgb(0x6b8cff), 0.3);
        let c = Palette::new(true, rgb(0x6b8cff), 2.0);
        let d = Palette::new(true, rgb(0x6b8cff), 0.95);
        assert_eq!(a.tint, b.tint);
        assert_eq!(c.tint, d.tint);
    }
}
