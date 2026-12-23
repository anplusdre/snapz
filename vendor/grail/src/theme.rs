//! Design tokens, light/dark themes, accents and OKLab color math.
use crate::ctx::{clampf, fmax, fmin, rgba, PI};
use crate::*;

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}
fn linear_to_srgb(c: f32) -> f32 {
    let c = clampf(c, 0.0, 1.0);
    if c <= 0.0031308 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

#[derive(Clone, Copy)]
struct Lab {
    l: f32,
    a: f32,
    b: f32,
}

fn to_oklab(c: Color) -> Lab {
    let r = srgb_to_linear(c.r as f32 / 255.0);
    let g = srgb_to_linear(c.g as f32 / 255.0);
    let b = srgb_to_linear(c.b as f32 / 255.0);
    let l = 0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b;
    let m = 0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b;
    let s = 0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b;
    let (l, m, s) = (l.cbrt(), m.cbrt(), s.cbrt());
    Lab {
        l: 0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        a: 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        b: 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
    }
}

fn from_oklab(o: Lab, alpha: f32) -> Color {
    let l = o.l + 0.3963377774 * o.a + 0.2158037573 * o.b;
    let m = o.l - 0.1055613458 * o.a - 0.0638541728 * o.b;
    let s = o.l - 0.0894841775 * o.a - 1.2914855480 * o.b;
    let (l, m, s) = (l * l * l, m * m * m, s * s * s);
    let r = 4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s;
    let g = -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s;
    let b = -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s;
    Color {
        r: (linear_to_srgb(r) * 255.0 + 0.5) as u8,
        g: (linear_to_srgb(g) * 255.0 + 0.5) as u8,
        b: (linear_to_srgb(b) * 255.0 + 0.5) as u8,
        a: (clampf(alpha, 0.0, 1.0) * 255.0 + 0.5) as u8,
    }
}

/// OKLCH color (lightness 0..1, chroma, hue in degrees).
pub fn oklch(l: f32, c: f32, h: f32, alpha: f32) -> Color {
    let hr = h * PI / 180.0;
    from_oklab(
        Lab {
            l,
            a: c * hr.cos(),
            b: c * hr.sin(),
        },
        alpha,
    )
}

/// The same hue at OKLab lightness `l`, its chroma scaled by `ck` (a light tone made deep enough for white text).
pub(crate) fn with_lightness(c: Color, l: f32, ck: f32) -> Color {
    let lab = to_oklab(c);
    from_oklab(
        Lab {
            l,
            a: lab.a * ck,
            b: lab.b * ck,
        },
        c.a as f32 / 255.0,
    )
}

/// Mix in OKLab, like CSS color-mix(in oklab).
pub fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = clampf(t, 0.0, 1.0);
    if t <= 0.0 {
        return a;
    }
    if t >= 1.0 {
        return b;
    }
    let aa = a.a as f32 / 255.0;
    let ba = b.a as f32 / 255.0;
    let la = to_oklab(a);
    let lb = to_oklab(b);
    let alpha = aa + (ba - aa) * t;
    if alpha <= 0.0001 {
        return rgba(0, 0, 0, 0);
    }
    let o = Lab {
        l: (la.l * aa * (1.0 - t) + lb.l * ba * t) / alpha,
        a: (la.a * aa * (1.0 - t) + lb.a * ba * t) / alpha,
        b: (la.b * aa * (1.0 - t) + lb.b * ba * t) / alpha,
    };
    from_oklab(o, alpha)
}

fn rel_lum(c: Color) -> f32 {
    0.2126 * srgb_to_linear(c.r as f32 / 255.0)
        + 0.7152 * srgb_to_linear(c.g as f32 / 255.0)
        + 0.0722 * srgb_to_linear(c.b as f32 / 255.0)
}

/// fg stepped in OKLab lightness away from bg until it reaches the WCAG ratio.
pub(crate) fn legible(mut fg: Color, bg: Color, ratio: f32) -> Color {
    let lb = rel_lum(bg);
    let darken = lb > 0.18;
    let mut o = to_oklab(fg);
    for _ in 0..24 {
        let lf = rel_lum(fg);
        let cr = (fmax(lf, lb) + 0.05) / (fmin(lf, lb) + 0.05);
        if cr >= ratio {
            break;
        }
        o.l = clampf(o.l + if darken { -0.025 } else { 0.025 }, 0.0, 1.0);
        o.a *= 0.97;
        o.b *= 0.97;
        fg = from_oklab(o, fg.a as f32 / 255.0);
    }
    fg
}

/// c at OKLab lightness L with its chroma scaled.
pub(crate) fn shade(c: Color, l: f32, chroma_mul: f32) -> Color {
    let mut o = to_oklab(c);
    o.l = l;
    o.a *= chroma_mul;
    o.b *= chroma_mul;
    from_oklab(o, c.a as f32 / 255.0)
}

/// Multiplies alpha.
pub fn alpha(mut c: Color, m: f32) -> Color {
    c.a = clampf(c.a as f32 * m + 0.5, 0.0, 255.0) as u8;
    c
}

fn hexa(rgb: u32, a: u8) -> Color {
    Color {
        r: (rgb >> 16) as u8,
        g: (rgb >> 8) as u8,
        b: rgb as u8,
        a,
    }
}
fn gray(l: f32) -> Color {
    oklch(l, 0.0, 0.0, 1.0)
}

struct AccentDef {
    accent: u32,
    strong: u32,
    subtle_a: u8,
    fg: u32,
    d_accent: u32,
    d_strong: u32,
    d_subtle_a: u8,
    d_fg: u32,
    control_on: u32,
    control_glyph: u32,
    d_control_on: u32,
    d_control_glyph: u32,
}

macro_rules! acc {
    ($a:expr, $s:expr, $sa:expr, $f:expr, $da:expr, $ds:expr, $dsa:expr, $df:expr, $co:expr, $cg:expr, $dco:expr, $dcg:expr) => {
        AccentDef {
            accent: $a,
            strong: $s,
            subtle_a: $sa,
            fg: $f,
            d_accent: $da,
            d_strong: $ds,
            d_subtle_a: $dsa,
            d_fg: $df,
            control_on: $co,
            control_glyph: $cg,
            d_control_on: $dco,
            d_control_glyph: $dcg,
        }
    };
}

static ACCENTS: [AccentDef; ACCENT_COUNT] = [
    acc!(0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0),
    acc!(
        0x7747ff, 0x5528ce, 0x21, 0xffffff, 0xa78bff, 0xc7b7ff, 0x38, 0x15102b, 0x7747ff, 0xffffff,
        0x8a66ff, 0xffffff
    ),
    acc!(
        0x0562ef, 0x074db7, 0x1f, 0xffffff, 0x6ba3ff, 0xa4c7ff, 0x38, 0x0b1526, 0x0562ef, 0xffffff,
        0x3b82f6, 0xffffff
    ),
    acc!(
        0x00864b, 0x006c36, 0x21, 0xffffff, 0x53dca6, 0x93efd0, 0x33, 0x102016, 0x00864b, 0xffffff,
        0x1fae78, 0xffffff
    ),
    acc!(
        0xf3ad20, 0x9c6300, 0x29, 0x20190d, 0xffcb62, 0xffe0a1, 0x33, 0x20190d, 0xeda11a, 0x2a1c03,
        0xe8a52a, 0x241803
    ),
    acc!(
        0xc25300, 0xa43d00, 0x21, 0xffffff, 0xffad5e, 0xffd0a0, 0x33, 0x17130f, 0xc25300, 0xffffff,
        0xef873a, 0xffffff
    ),
    acc!(
        0xd1403a, 0xb12926, 0x24, 0xffffff, 0xff9386, 0xffc1ba, 0x33, 0x21110f, 0xd1403a, 0xffffff,
        0xec6a60, 0xffffff
    ),
    acc!(
        0xd23286, 0xb2186e, 0x24, 0xffffff, 0xff8bc5, 0xffc0df, 0x33, 0x250f1b, 0xd23286, 0xffffff,
        0xe457a0, 0xffffff
    ),
];

fn sh(y: f32, blur: f32, spread: f32, alpha: f32) -> Shadow {
    Shadow {
        y,
        blur,
        spread,
        alpha,
    }
}

pub(crate) fn theme_build(mode: ThemeMode, accent: Accent) -> Theme {
    use Token::*;
    let mut t = Theme::default();
    let dark = mode == ThemeMode::Dark;
    let c = &mut t.colors;
    let set = |c: &mut [Color; TOKEN_COUNT], k: Token, v: Color| c[k as usize] = v;
    if !dark {
        set(c, Background, gray(1.0));
        set(c, Surface, gray(1.0));
        set(c, SurfaceRaised, gray(1.0));
        set(c, SurfaceMuted, gray(0.978));
        set(c, Foreground, gray(0.15));
        set(c, TextSecondary, gray(0.46));
        set(c, TextMuted, gray(0.565));
        set(c, Border, gray(0.915));
        set(c, BorderSubtle, gray(0.955));
        set(c, BorderStrong, gray(0.665));
        set(c, ControlOn, gray(0.23));
        set(c, ControlGlyph, gray(1.0));
        set(c, ControlTrack, gray(0.895));
        set(c, ControlTrackHover, gray(0.86));
        set(c, ControlThumb, gray(1.0));
        set(c, ControlThumbOn, gray(1.0));
        t.tone_teal = oklch(0.50, 0.095, 182.0, 1.0);
        t.tone_sky = oklch(0.51, 0.11, 240.0, 1.0);
        t.tone_orchid = oklch(0.52, 0.17, 322.0, 1.0);
        t.tone_violet = oklch(0.51, 0.16, 290.0, 1.0);
        t.tone_rose = oklch(0.53, 0.18, 10.0, 1.0);
        t.tone_amber = oklch(0.55, 0.12, 68.0, 1.0);
        t.tone_green = oklch(0.50, 0.12, 162.0, 1.0);
        set(c, Scrim, rgba(10, 10, 12, 82));
    } else {
        set(c, Background, gray(0.18));
        set(c, Surface, gray(0.21));
        set(c, SurfaceRaised, gray(0.24));
        set(c, SurfaceMuted, gray(0.26));
        set(c, Foreground, gray(0.96));
        set(c, TextSecondary, gray(0.77));
        set(c, TextMuted, gray(0.64));
        set(c, Border, gray(0.29));
        set(c, BorderSubtle, gray(0.25));
        set(c, BorderStrong, gray(0.515));
        set(c, ControlOn, gray(0.93));
        set(c, ControlGlyph, gray(0.19));
        set(c, ControlTrack, gray(0.33));
        set(c, ControlTrackHover, gray(0.37));
        set(c, ControlThumb, gray(0.97));
        set(c, ControlThumbOn, gray(0.19));
        t.tone_teal = oklch(0.79, 0.13, 182.0, 1.0);
        t.tone_sky = oklch(0.79, 0.095, 236.0, 1.0);
        t.tone_orchid = oklch(0.76, 0.15, 322.0, 1.0);
        t.tone_violet = oklch(0.74, 0.125, 290.0, 1.0);
        t.tone_rose = oklch(0.71, 0.155, 8.0, 1.0);
        t.tone_amber = oklch(0.83, 0.12, 78.0, 1.0);
        t.tone_green = oklch(0.79, 0.14, 162.0, 1.0);
        set(c, Scrim, rgba(0, 0, 0, 140));
    }
    let c = &mut t.colors;
    c[Success as usize] = t.tone_green;
    c[Warning as usize] = t.tone_amber;
    c[Danger as usize] = if dark {
        oklch(0.70, 0.16, 24.0, 1.0)
    } else {
        oklch(0.55, 0.19, 27.0, 1.0)
    };
    c[Info as usize] = t.tone_sky;
    c[Hover as usize] = alpha(c[Foreground as usize], 0.05);
    c[Active as usize] = alpha(c[Foreground as usize], 0.075);

    let a = &ACCENTS[accent as usize];
    let series_l = if dark { 0.73 } else { 0.58 };
    let mut series_h = 250.0f32;
    if accent == crate::Accent::Neutral {
        c[Token::Accent as usize] = gray(if dark { 0.80 } else { 0.33 });
        c[AccentStrong as usize] = gray(if dark { 0.91 } else { 0.24 });
        c[AccentSubtle as usize] = oklch(
            if dark { 0.80 } else { 0.33 },
            0.0,
            0.0,
            if dark { 0.13 } else { 0.10 },
        );
        c[AccentForeground as usize] = c[Background as usize];
    } else {
        c[Token::Accent as usize] = hexa(if dark { a.d_accent } else { a.accent }, 255);
        c[AccentStrong as usize] = hexa(if dark { a.d_strong } else { a.strong }, 255);
        c[AccentSubtle as usize] = hexa(a.accent, if dark { a.d_subtle_a } else { a.subtle_a });
        c[AccentForeground as usize] = hexa(if dark { a.d_fg } else { a.fg }, 255);
        c[ControlOn as usize] = hexa(if dark { a.d_control_on } else { a.control_on }, 255);
        c[ControlGlyph as usize] = hexa(
            if dark {
                a.d_control_glyph
            } else {
                a.control_glyph
            },
            255,
        );
        c[ControlThumbOn as usize] = hexa(0xffffff, 255);
        let lab = to_oklab(c[Token::Accent as usize]);
        series_h = lab.b.atan2(lab.a) * 180.0 / PI;
    }
    c[FocusRing as usize] = mix(
        c[Token::Accent as usize],
        c[Background as usize],
        if dark { 0.35 } else { 0.45 },
    );
    if accent == crate::Accent::Neutral {
        c[FocusRing as usize] = oklch(series_l, 0.15, 250.0, 0.9);
    }

    const SP: [[u32; 6]; 2] = [
        [0x2a78d6, 0xeb6834, 0x1baf7a, 0x6250d6, 0xeda100, 0xe87ba4],
        [0x4892ed, 0xe8672e, 0x20ab7a, 0x8e7fe6, 0xd17f00, 0xdd6197],
    ];
    const SH: [f32; 6] = [252.0, 45.0, 165.0, 285.0, 80.0, 350.0];
    let mut first = 0usize;
    if accent != crate::Accent::Neutral {
        let mut best = 1e9f32;
        for i in 0..6 {
            let d = ((SH[i] - series_h + 540.0) % 360.0 - 180.0).abs();
            if d < best {
                best = d;
                first = i;
            }
        }
    }
    for i in 0..6 {
        let v = SP[dark as usize][(first + i) % 6];
        c[Series1 as usize + i] = rgba(
            (v >> 16) as u8 as i32,
            (v >> 8) as u8 as i32,
            v as u8 as i32,
            255,
        );
    }

    t.radius_control = 10.0;
    t.radius_panel = 14.0;
    t.radius_surface = 18.0;
    t.control_sm = 30.0;
    t.control_md = 36.0;
    t.control_lg = 44.0;
    t.text_xs = 11.0;
    t.text_sm = 12.0;
    t.text_body = 13.0;
    t.text_lg = 15.0;
    t.heading = [36.0, 28.0, 22.0, 17.0];
    if !dark {
        t.shadow_resting[0] = sh(1.0, 2.0, 0.0, 0.035);
        t.shadow_raised[0] = sh(6.0, 18.0, 0.0, 0.065);
        t.shadow_raised[1] = sh(1.0, 3.0, 0.0, 0.035);
        t.shadow_floating[0] = sh(12.0, 32.0, -4.0, 0.12);
        t.shadow_floating[1] = sh(1.0, 3.0, 0.0, 0.06);
    } else {
        t.shadow_resting[0] = sh(1.0, 2.0, 0.0, 0.18);
        t.shadow_raised[0] = sh(8.0, 22.0, 0.0, 0.22);
        t.shadow_floating[0] = sh(14.0, 36.0, -4.0, 0.40);
        t.shadow_floating[1] = sh(1.0, 3.0, 0.0, 0.24);
    }
    t.motion = 1.0;
    t.font_scale = 1.0;
    t
}

impl Ctx {
    pub(crate) fn theme_init(&mut self, mode: ThemeMode, accent: Accent) {
        self.mode = mode;
        self.accent = accent;
        self.target_theme = theme_build(mode, accent);
        self.theme = self.target_theme.clone();
        self.from_theme = self.theme.clone();
        self.theme_t = 1.0;
    }

    fn theme_retarget(&mut self) {
        let keep = self.theme.clone();
        self.from_theme = self.theme.clone();
        self.target_theme = theme_build(self.mode, self.accent);
        self.target_theme.shadow_resting = keep.shadow_resting;
        self.target_theme.radius_control = keep.radius_control;
        self.target_theme.radius_panel = keep.radius_panel;
        self.target_theme.radius_surface = keep.radius_surface;
        self.target_theme.motion = keep.motion;
        self.target_theme.font_scale = keep.font_scale;
        self.theme_t = 0.0;
    }

    pub fn set_theme(&mut self, mode: ThemeMode) {
        if mode == self.mode {
            return;
        }
        self.mode = mode;
        self.theme_retarget();
    }
    pub fn theme_mode(&self) -> ThemeMode {
        self.mode
    }
    pub fn set_accent(&mut self, accent: Accent) {
        if accent == self.accent {
            return;
        }
        self.accent = accent;
        self.theme_retarget();
    }
    pub fn accent(&self) -> Accent {
        self.accent
    }
    /// The active theme. Edit it to customize; changes apply next frame.
    pub fn theme_mut(&mut self) -> &mut Theme {
        &mut self.theme
    }
    pub fn theme(&self) -> &Theme {
        &self.theme
    }
    pub fn set_reduced_motion(&mut self, reduced: bool) {
        self.reduced_motion = reduced;
        self.theme.motion = if reduced { 0.0 } else { 1.0 };
        self.target_theme.motion = self.theme.motion;
    }

    pub(crate) fn theme_update(&mut self) {
        if self.theme_t >= 1.0 {
            return;
        }
        let dur = 0.32
            * if self.theme.motion > 0.0 {
                self.theme.motion
            } else {
                0.0
            };
        self.theme_t = if dur > 0.0 {
            fmin(1.0, self.theme_t + self.dt / dur)
        } else {
            1.0
        };
        let mut t = self.theme_t;
        t = 1.0 - (1.0 - t) * (1.0 - t) * (1.0 - t);
        for i in 0..TOKEN_COUNT {
            self.theme.colors[i] = mix(self.from_theme.colors[i], self.target_theme.colors[i], t);
        }
        let (f, g) = (&self.from_theme, &self.target_theme);
        let tones = [
            mix(f.tone_sky, g.tone_sky, t),
            mix(f.tone_teal, g.tone_teal, t),
            mix(f.tone_green, g.tone_green, t),
            mix(f.tone_amber, g.tone_amber, t),
            mix(f.tone_rose, g.tone_rose, t),
            mix(f.tone_orchid, g.tone_orchid, t),
            mix(f.tone_violet, g.tone_violet, t),
        ];
        let th = &mut self.theme;
        [
            th.tone_sky,
            th.tone_teal,
            th.tone_green,
            th.tone_amber,
            th.tone_rose,
            th.tone_orchid,
            th.tone_violet,
        ] = tones;
        th.shadow_resting = self.target_theme.shadow_resting;
        th.shadow_raised = self.target_theme.shadow_raised;
        th.shadow_floating = self.target_theme.shadow_floating;
        if self.theme_t < 1.0 {
            self.animating = true;
        }
    }

    pub fn token_color(&self, token: Token) -> Color {
        let t = token as usize;
        if t == 0 || t >= TOKEN_COUNT {
            return rgba(0, 0, 0, 0);
        }
        self.theme.colors[t]
    }

    /// Resolves tokens to concrete colors.
    pub fn color_of(&self, c: Color) -> Color {
        if c.is_token() {
            let t = c.r as usize;
            if t >= TOKEN_COUNT {
                return rgba(0, 0, 0, 0);
            }
            return self.theme.colors[t];
        }
        c
    }

    #[inline]
    pub(crate) fn c(&self, t: Token) -> Color {
        self.theme.colors[t as usize]
    }

    pub(crate) fn tone_color(&self, tone: Tone) -> Color {
        let t = &self.theme;
        match tone {
            Tone::Info => t.tone_sky,
            Tone::Success => t.colors[Token::Success as usize],
            Tone::Warning => t.colors[Token::Warning as usize],
            Tone::Danger => t.colors[Token::Danger as usize],
            Tone::Violet => t.tone_violet,
            Tone::Teal => t.tone_teal,
            Tone::Rose => t.tone_orchid,
            Tone::Accent => t.colors[Token::Accent as usize],
            Tone::Neutral => t.colors[Token::TextSecondary as usize],
        }
    }
}
