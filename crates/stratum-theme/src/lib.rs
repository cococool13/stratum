//! Shared Stratum skin: one palette for the `stratum` CLI/TUI and `stratum-gui`.
//!
//! Three themes, built from two approved palette ladders:
//! Moon haze (`#3A404E #A19D98 #E2D8C7 #747883 #232836`, film grain, 5% lightness) and
//! Shrine gate (`#10121E #2D1827 #7C2D32 #C57B71 #E2D3CE`, CRT scanlines, 18 px triad).
//! Tokens marked "derived" are mixes of ladder steps or status hues tuned to pass WCAG AA.

mod config;
pub mod labels;

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

pub use config::{
    ENV_THEME, ENV_THEME_FILE, FILE_NAME, ThemeConfig, ThemeError, config_path, load, load_from,
    resolve, save, save_to, set_theme,
};

/// 24-bit sRGB colour, serialized as `#RRGGBB`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub const fn hex(v: u32) -> Self {
        Self((v >> 16) as u8, (v >> 8) as u8, v as u8)
    }

    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.0, self.1, self.2)
    }

    pub fn parse(s: &str) -> Option<Self> {
        let h = s.trim().strip_prefix('#')?;
        if h.len() != 6 || !h.is_ascii() {
            return None;
        }
        u32::from_str_radix(h, 16).ok().map(Self::hex)
    }

    /// WCAG 2.x relative luminance.
    pub fn relative_luminance(self) -> f64 {
        fn channel(c: u8) -> f64 {
            let c = f64::from(c) / 255.0;
            if c <= 0.040_45 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * channel(self.0) + 0.7152 * channel(self.1) + 0.0722 * channel(self.2)
    }

    /// WCAG 2.x contrast ratio, from 1.0 to 21.0.
    pub fn contrast(self, other: Self) -> f64 {
        let (a, b) = (self.relative_luminance(), other.relative_luminance());
        let (hi, lo) = if a >= b { (a, b) } else { (b, a) };
        (hi + 0.05) / (lo + 0.05)
    }

    /// Linear mix in sRGB space: `t = 0` is `self`, `t = 1` is `other`.
    pub fn mix(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let ch = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
        Self(
            ch(self.0, other.0),
            ch(self.1, other.1),
            ch(self.2, other.2),
        )
    }
}

impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02X}{:02X}{:02X}", self.0, self.1, self.2)
    }
}

impl Serialize for Rgb {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(d)?;
        Self::parse(&raw)
            .ok_or_else(|| serde::de::Error::custom(format!("expected #RRGGBB, got '{raw}'")))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeId {
    /// Moon haze slate with a Shrine gate oxide accent. The flagship.
    #[default]
    OxideHaze,
    /// Moon haze only, daylight-first.
    MoonHaze,
    /// Shrine gate only, obsidian CRT console.
    ShrineGate,
}

impl ThemeId {
    pub const ALL: [Self; 3] = [Self::OxideHaze, Self::MoonHaze, Self::ShrineGate];

    pub const fn slug(self) -> &'static str {
        match self {
            Self::OxideHaze => "oxide-haze",
            Self::MoonHaze => "moon-haze",
            Self::ShrineGate => "shrine-gate",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::OxideHaze => "Oxide Haze",
            Self::MoonHaze => "Moon Haze",
            Self::ShrineGate => "Shrine Gate",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::OxideHaze => Self::MoonHaze,
            Self::MoonHaze => Self::ShrineGate,
            Self::ShrineGate => Self::OxideHaze,
        }
    }

    pub fn palette(self) -> ThemePalette {
        ThemePalette::of(self)
    }
}

impl fmt::Display for ThemeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.slug())
    }
}

impl FromStr for ThemeId {
    type Err = ThemeError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let key: String = s
            .trim()
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_lowercase())
            .collect();
        match key.as_str() {
            "oxidehaze" | "oxide" => Ok(Self::OxideHaze),
            "moonhaze" | "moon" => Ok(Self::MoonHaze),
            "shrinegate" | "shrine" => Ok(Self::ShrineGate),
            _ => Err(ThemeError::UnknownTheme(s.trim().to_string())),
        }
    }
}

/// Every colour either front end is allowed to use.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThemePalette {
    pub id: ThemeId,
    /// True when the canvas is dark and ink is light.
    pub dark: bool,
    /// Full-bleed canvas.
    pub background: Rgb,
    /// Panels and ruled-row grounds, one step off the canvas.
    pub surface: Rgb,
    /// Floating layers: palette, popovers, selected rows. Body ink only (no muted ink here).
    pub elevated: Rgb,
    /// 1 px rules and borders. Decorative, so not held to a contrast floor.
    pub hairline: Rgb,
    /// Body text. At least 4.5:1 on background, surface and elevated.
    pub ink_primary: Rgb,
    /// Supporting text. At least 4.5:1 on background and surface.
    pub ink_secondary: Rgb,
    /// Labels and hints at UI size. At least 3:1 on background and surface.
    pub ink_muted: Rgb,
    /// The one accent, used as a fill or as the light source.
    pub accent: Rgb,
    /// The accent at reading strength: figures, bars, focus. At least 3:1 on background and surface.
    pub accent_hot: Rgb,
    /// Text set on an `accent` fill. At least 4.5:1.
    pub on_accent: Rgb,
    /// Tier 1.
    pub safe: Rgb,
    /// Tier 2.
    pub caution: Rgb,
    /// Tier 3.
    pub warning: Rgb,
    /// Tier 4 and destructive controls.
    pub danger: Rgb,
    /// Film grain strength as a lightness fraction (0.05 is 5%). Zero disables grain.
    pub grain_alpha: f32,
    /// Width of one RGB phosphor triad in pixels. Zero disables scanlines.
    pub scanline_triad_px: u16,
}

/// Names accepted in the `[overrides]` table of `stratum-theme.toml`.
pub const COLOR_TOKENS: [&str; 14] = [
    "background",
    "surface",
    "elevated",
    "hairline",
    "ink_primary",
    "ink_secondary",
    "ink_muted",
    "accent",
    "accent_hot",
    "on_accent",
    "safe",
    "caution",
    "warning",
    "danger",
];

impl ThemePalette {
    pub fn of(id: ThemeId) -> Self {
        // Moon haze ladder.
        const SLATE: Rgb = Rgb::hex(0x3A404E);
        const WARM_GREY: Rgb = Rgb::hex(0xA19D98);
        const BONE: Rgb = Rgb::hex(0xE2D8C7);
        const COOL_GREY: Rgb = Rgb::hex(0x747883);
        const DEEP_SLATE: Rgb = Rgb::hex(0x232836);
        // Shrine gate ladder.
        const OBSIDIAN: Rgb = Rgb::hex(0x10121E);
        const PLUM: Rgb = Rgb::hex(0x2D1827);
        const OXIDE: Rgb = Rgb::hex(0x7C2D32);
        const CINNABAR: Rgb = Rgb::hex(0xC57B71);
        const PORCELAIN: Rgb = Rgb::hex(0xE2D3CE);

        match id {
            ThemeId::OxideHaze => Self {
                id,
                dark: true,
                background: DEEP_SLATE,
                surface: DEEP_SLATE.mix(SLATE, 0.25), // derived
                elevated: SLATE,
                hairline: SLATE.mix(COOL_GREY, 0.35), // derived
                ink_primary: BONE,
                ink_secondary: WARM_GREY,
                ink_muted: COOL_GREY,
                accent: OXIDE,
                accent_hot: CINNABAR,
                on_accent: PORCELAIN,
                safe: Rgb::hex(0x9DB8A0),    // derived
                caution: Rgb::hex(0xD9B36C), // derived
                warning: Rgb::hex(0xDE9865), // derived
                danger: Rgb::hex(0xEB8A82),  // derived
                grain_alpha: 0.05,
                scanline_triad_px: 18,
            },
            ThemeId::MoonHaze => Self {
                id,
                dark: false,
                background: BONE,
                surface: BONE.mix(Rgb(255, 255, 255), 0.30), // derived
                elevated: BONE.mix(Rgb(255, 255, 255), 0.55), // derived
                hairline: WARM_GREY,
                ink_primary: DEEP_SLATE,
                ink_secondary: SLATE,
                ink_muted: COOL_GREY,
                accent: SLATE,
                accent_hot: DEEP_SLATE,
                on_accent: BONE,
                safe: Rgb::hex(0x2E5A44),    // derived
                caution: Rgb::hex(0x6E5210), // derived
                warning: Rgb::hex(0x8A4718), // derived
                danger: Rgb::hex(0x8E2A2E),  // derived
                grain_alpha: 0.05,
                scanline_triad_px: 0,
            },
            ThemeId::ShrineGate => Self {
                id,
                dark: true,
                background: OBSIDIAN,
                surface: OBSIDIAN.mix(PLUM, 0.45), // derived
                elevated: PLUM,
                hairline: PLUM.mix(OXIDE, 0.45), // derived
                ink_primary: PORCELAIN,
                ink_secondary: CINNABAR.mix(PORCELAIN, 0.5), // derived
                ink_muted: CINNABAR.mix(PLUM, 0.3),          // derived
                accent: OXIDE,
                accent_hot: CINNABAR,
                on_accent: PORCELAIN,
                safe: Rgb::hex(0x8FB59A),    // derived
                caution: Rgb::hex(0xD8B26A), // derived
                warning: Rgb::hex(0xE08A5A), // derived
                danger: Rgb::hex(0xF0655A),  // derived
                grain_alpha: 0.0,
                scanline_triad_px: 18,
            },
        }
    }

    /// Named colour tokens in display order.
    pub fn tokens(&self) -> [(&'static str, Rgb); 14] {
        [
            ("background", self.background),
            ("surface", self.surface),
            ("elevated", self.elevated),
            ("hairline", self.hairline),
            ("ink_primary", self.ink_primary),
            ("ink_secondary", self.ink_secondary),
            ("ink_muted", self.ink_muted),
            ("accent", self.accent),
            ("accent_hot", self.accent_hot),
            ("on_accent", self.on_accent),
            ("safe", self.safe),
            ("caution", self.caution),
            ("warning", self.warning),
            ("danger", self.danger),
        ]
    }

    /// Replaces one colour token by name. Returns false for an unknown name.
    pub fn set_token(&mut self, name: &str, value: Rgb) -> bool {
        let slot = match name {
            "background" => &mut self.background,
            "surface" => &mut self.surface,
            "elevated" => &mut self.elevated,
            "hairline" => &mut self.hairline,
            "ink_primary" => &mut self.ink_primary,
            "ink_secondary" => &mut self.ink_secondary,
            "ink_muted" => &mut self.ink_muted,
            "accent" => &mut self.accent,
            "accent_hot" => &mut self.accent_hot,
            "on_accent" => &mut self.on_accent,
            "safe" => &mut self.safe,
            "caution" => &mut self.caution,
            "warning" => &mut self.warning,
            "danger" => &mut self.danger,
            _ => return false,
        };
        *slot = value;
        true
    }

    /// Risk colour for a tier code 1 to 4.
    pub const fn tier_color(&self, tier_code: u8) -> Rgb {
        match tier_code {
            1 => self.safe,
            2 => self.caution,
            3 => self.warning,
            _ => self.danger,
        }
    }

    /// Every pair this palette promises to keep readable, with its WCAG floor.
    pub fn contrast_checks(&self) -> Vec<ContrastCheck> {
        let grounds = [("background", self.background), ("surface", self.surface)];
        let mut out = Vec::new();
        let mut push = |ink: &'static str, fg: Rgb, ground: &'static str, bg: Rgb, floor: f64| {
            out.push(ContrastCheck {
                ink,
                ground,
                ratio: fg.contrast(bg),
                floor,
            });
        };
        for (ground, bg) in grounds {
            push("ink_primary", self.ink_primary, ground, bg, 4.5);
            push("ink_secondary", self.ink_secondary, ground, bg, 4.5);
            push("ink_muted", self.ink_muted, ground, bg, 3.0);
            push("accent_hot", self.accent_hot, ground, bg, 3.0);
            push("safe", self.safe, ground, bg, 4.5);
            push("caution", self.caution, ground, bg, 4.5);
            push("warning", self.warning, ground, bg, 4.5);
            push("danger", self.danger, ground, bg, 4.5);
        }
        push(
            "ink_primary",
            self.ink_primary,
            "elevated",
            self.elevated,
            4.5,
        );
        push("on_accent", self.on_accent, "accent", self.accent, 4.5);
        // The primary button is an ink_primary fill with background-coloured text.
        push(
            "background",
            self.background,
            "ink_primary",
            self.ink_primary,
            4.5,
        );
        out
    }
}

/// One audited ink/ground pair.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContrastCheck {
    pub ink: &'static str,
    pub ground: &'static str,
    pub ratio: f64,
    pub floor: f64,
}

impl ContrastCheck {
    pub fn passes(&self) -> bool {
        self.ratio >= self.floor
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn contrast_math_matches_wcag_reference_values() {
        let black = Rgb(0, 0, 0);
        let white = Rgb(255, 255, 255);
        assert!((black.contrast(white) - 21.0).abs() < 1e-9);
        assert!((white.contrast(white) - 1.0).abs() < 1e-9);
        // #767676 on white is the canonical 4.54:1 AA boundary grey.
        assert!((Rgb::hex(0x767676).contrast(white) - 4.54).abs() < 0.01);
    }

    #[test]
    fn primary_body_ink_meets_aa_on_canvas_and_surface_in_all_themes() {
        for id in ThemeId::ALL {
            let p = id.palette();
            for (name, ground) in [
                ("background", p.background),
                ("surface", p.surface),
                ("elevated", p.elevated),
            ] {
                let ratio = p.ink_primary.contrast(ground);
                assert!(
                    ratio >= 4.5,
                    "{id}: ink_primary on {name} is {ratio:.2}:1, below 4.5:1"
                );
            }
        }
    }

    #[test]
    fn every_promised_pair_meets_its_floor_in_all_themes() {
        for id in ThemeId::ALL {
            for check in id.palette().contrast_checks() {
                assert!(
                    check.passes(),
                    "{id}: {} on {} is {:.2}:1, below {:.1}:1",
                    check.ink,
                    check.ground,
                    check.ratio,
                    check.floor
                );
            }
        }
    }

    #[test]
    fn palettes_carry_the_exact_approved_ladder_hexes() {
        let oxide = ThemeId::OxideHaze.palette();
        assert_eq!(oxide.background.to_hex(), "#232836");
        assert_eq!(oxide.elevated.to_hex(), "#3A404E");
        assert_eq!(oxide.ink_primary.to_hex(), "#E2D8C7");
        assert_eq!(oxide.ink_secondary.to_hex(), "#A19D98");
        assert_eq!(oxide.ink_muted.to_hex(), "#747883");
        assert_eq!(oxide.accent.to_hex(), "#7C2D32");
        assert_eq!(oxide.accent_hot.to_hex(), "#C57B71");
        assert_eq!(oxide.on_accent.to_hex(), "#E2D3CE");

        let moon = ThemeId::MoonHaze.palette();
        assert_eq!(moon.background.to_hex(), "#E2D8C7");
        assert_eq!(moon.ink_primary.to_hex(), "#232836");
        assert_eq!(moon.ink_secondary.to_hex(), "#3A404E");
        assert_eq!(moon.ink_muted.to_hex(), "#747883");
        assert_eq!(moon.hairline.to_hex(), "#A19D98");

        let shrine = ThemeId::ShrineGate.palette();
        assert_eq!(shrine.background.to_hex(), "#10121E");
        assert_eq!(shrine.elevated.to_hex(), "#2D1827");
        assert_eq!(shrine.accent.to_hex(), "#7C2D32");
        assert_eq!(shrine.accent_hot.to_hex(), "#C57B71");
        assert_eq!(shrine.ink_primary.to_hex(), "#E2D3CE");
    }

    #[test]
    fn effects_match_the_reference_images() {
        assert!((ThemeId::OxideHaze.palette().grain_alpha - 0.05).abs() < f32::EPSILON);
        assert!((ThemeId::MoonHaze.palette().grain_alpha - 0.05).abs() < f32::EPSILON);
        assert_eq!(ThemeId::MoonHaze.palette().scanline_triad_px, 0);
        assert_eq!(ThemeId::ShrineGate.palette().scanline_triad_px, 18);
        assert_eq!(ThemeId::OxideHaze.palette().scanline_triad_px, 18);
    }

    #[test]
    fn theme_ids_parse_from_slugs_and_cycle() {
        for id in ThemeId::ALL {
            assert_eq!(id.slug().parse::<ThemeId>().expect("slug parses"), id);
            assert_eq!(id.label().parse::<ThemeId>().expect("label parses"), id);
        }
        assert_eq!(
            "oxide".parse::<ThemeId>().expect("short"),
            ThemeId::OxideHaze
        );
        assert!("dracula".parse::<ThemeId>().is_err());
        assert_eq!(ThemeId::OxideHaze.next().next().next(), ThemeId::OxideHaze);
    }

    #[test]
    fn rgb_hex_roundtrips() {
        let c = Rgb::parse("#7c2d32").expect("lowercase hex parses");
        assert_eq!(c, Rgb(0x7C, 0x2D, 0x32));
        assert_eq!(c.to_hex(), "#7C2D32");
        assert!(Rgb::parse("7C2D32").is_none());
        assert!(Rgb::parse("#7C2D3").is_none());
    }
}
