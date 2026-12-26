//! Design tokens: the palette, the type roles, and how they land in egui.
//!
//! Dark is the polished theme. Light carries the same structure with
//! placeholder values so every widget is theme-aware from day one.

use std::sync::Arc;

use egui::epaint::text::{FontData, FontDefinitions};
use egui::{Color32, FontFamily, FontId, Stroke, TextStyle, Theme};
use fastube_core::model::UiTheme;

/// Font family names as registered in [`font_definitions`].
pub const INTER: &str = "inter";
pub const INTER_MEDIUM: &str = "inter_medium";
pub const INTER_SEMIBOLD: &str = "inter_semibold";
pub const INTER_BOLD: &str = "inter_bold";
pub const ICONS: &str = "lucide";

// Inter 4.1 (SIL OFL 1.1) and the Lucide icon font (ISC), both embedded
// unmodified; licences sit next to the files in assets/fonts.
static INTER_REGULAR_TTF: &[u8] = include_bytes!("../assets/fonts/Inter-Regular.ttf");
static INTER_MEDIUM_TTF: &[u8] = include_bytes!("../assets/fonts/Inter-Medium.ttf");
static INTER_SEMIBOLD_TTF: &[u8] = include_bytes!("../assets/fonts/Inter-SemiBold.ttf");
static INTER_BOLD_TTF: &[u8] = include_bytes!("../assets/fonts/Inter-Bold.ttf");
static LUCIDE_TTF: &[u8] = include_bytes!("../assets/fonts/lucide.ttf");

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// "#rrggbb" or "rrggbb", as saved for a user-chosen gradient tint.
pub fn parse_hex(text: &str) -> Option<Color32> {
    let digits = text.trim().trim_start_matches('#');
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(rgb(u32::from_str_radix(digits, 16).ok()?))
}

/// Mixes two colours channel by channel in display (gamma) space: `t` = 0
/// gives `a`, 1 gives `b`. Translucent colours blend correctly because
/// `Color32` is premultiplied.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let channel =
        |from: u8, to: u8| (f32::from(from) + (f32::from(to) - f32::from(from)) * t + 0.5) as u8;
    Color32::from_rgba_unmultiplied(
        channel(a.r(), b.r()),
        channel(a.g(), b.g()),
        channel(a.b(), b.b()),
        channel(a.a(), b.a()),
    )
}

/// Colours of one theme. Accent colours are not here: they follow the cover.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    /// Window background, and the bottom of the background gradient.
    pub bg: Color32,
    /// Sheets and dialogs.
    pub surface: Color32,
    /// Menus and popovers.
    pub menu: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub faint: Color32,
    /// Accent while nothing plays.
    pub accent_idle: Color32,
    /// Fill of the main pill and the play disc.
    pub primary: Color32,
    /// Glyph on `primary`.
    pub on_primary: Color32,
    /// Base of every glass fill: white in the dark theme, black in light.
    pub glass_base: Color32,
    /// Wash that darkens the side zones over the shared background.
    pub zone_wash: Color32,
    /// The title row notch: black at 42% in the dark theme.
    pub notch_fill: Color32,
    pub close_hover: Color32,
    pub danger: Color32,
}

/// Gradient colour while nothing plays: the brand purple, unless the user
/// picked a swatch.
pub const IDLE_TINT: Color32 = Color32::from_rgb(0x9D, 0x4D, 0xF0);

/// Glass alphas from the design: row hover, icon-button halo, button hover,
/// pressed, nav selected, input fill, divider.
pub const HOVER: f32 = 0.07;
pub const HALO: f32 = 0.10;
pub const BUTTON_HOVER: f32 = 0.14;
pub const PRESSED: f32 = 0.20;
pub const SELECTED: f32 = 0.12;
pub const INPUT: f32 = 0.08;
pub const DIVIDER: f32 = 0.08;

pub fn palette(theme: UiTheme) -> Palette {
    match theme {
        UiTheme::Dark => Palette {
            bg: rgb(0x0C0A0E),
            surface: rgb(0x1C1820),
            menu: rgb(0x26222A),
            text: rgb(0xF2F0F5),
            dim: rgb(0xB2ACBA),
            faint: rgb(0x827C8C),
            accent_idle: rgb(0xFF3048),
            primary: rgb(0xFFFFFF),
            on_primary: rgb(0x16141A),
            glass_base: rgb(0xFFFFFF),
            zone_wash: rgb(0x000000),
            notch_fill: Color32::from_black_alpha(107),
            close_hover: rgb(0xE81123),
            danger: rgb(0xE81123),
        },
        UiTheme::Light => Palette {
            bg: rgb(0xF6F4F8),
            surface: rgb(0xFCFBFD),
            menu: rgb(0xFFFFFF),
            text: rgb(0x16141A),
            dim: rgb(0x56525E),
            faint: rgb(0x7C7684),
            accent_idle: rgb(0xFF3048),
            primary: rgb(0x16141A),
            on_primary: rgb(0xFFFFFF),
            glass_base: rgb(0x000000),
            zone_wash: rgb(0x000000),
            notch_fill: Color32::from_white_alpha(140),
            close_hover: rgb(0xE81123),
            danger: rgb(0xC50F1F),
        },
    }
}

impl Palette {
    /// A translucent fill over whatever sits behind it.
    pub fn glass(&self, alpha: f32) -> Color32 {
        self.glass_base.gamma_multiply(alpha.clamp(0.0, 1.0))
    }

    /// Black at 15% over the shared background: the sidebar, queue and
    /// lyrics zones. Light mode gets a lighter wash.
    pub fn zone(&self) -> Color32 {
        self.zone_wash.gamma_multiply(self.zone_alpha())
    }

    /// The same wash over the plain background colour, solid: for a zone
    /// that floats over the page instead of lying beside it.
    pub fn zone_fill(&self) -> Color32 {
        mix(self.bg, self.zone_wash, self.zone_alpha())
    }

    fn zone_alpha(&self) -> f32 {
        if self.glass_base == Color32::WHITE {
            0.15
        } else {
            0.035
        }
    }

    pub fn divider(&self) -> Color32 {
        self.glass(DIVIDER)
    }
}

/// A text role: size and weight in one named thing, so no screen picks its
/// own font size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    ArtistName,
    PageTitle,
    Heading,
    TopResult,
    Brand,
    Title,
    Nav,
    NavSelected,
    Button,
    Chip,
    SidebarItem,
    SidebarSub,
    Body,
    MenuRow,
    Small,
    Byline,
    Time,
    Eyebrow,
    PlayerTitle,
    SettingsRow,
    LyricsBase,
    LyricsActive,
    FsTitle,
    FsArtist,
    Code,
}

impl Role {
    pub const fn name(self) -> &'static str {
        match self {
            Role::ArtistName => "artist name",
            Role::PageTitle => "page title",
            Role::Heading => "heading",
            Role::TopResult => "top result",
            Role::Brand => "brand",
            Role::Title => "title",
            Role::Nav => "nav item",
            Role::NavSelected => "nav item selected",
            Role::Button => "button",
            Role::Chip => "chip",
            Role::SidebarItem => "sidebar item",
            Role::SidebarSub => "sidebar sub",
            Role::Body => "body",
            Role::MenuRow => "menu row",
            Role::Small => "small",
            Role::Byline => "byline",
            Role::Time => "time",
            Role::Eyebrow => "eyebrow",
            Role::PlayerTitle => "player title",
            Role::SettingsRow => "settings row",
            Role::LyricsBase => "lyrics line",
            Role::LyricsActive => "lyrics active line",
            Role::FsTitle => "fullscreen title",
            Role::FsArtist => "fullscreen artist",
            Role::Code => "jam code",
        }
    }

    pub fn font(self) -> FontId {
        let (size, family) = match self {
            Role::ArtistName => (58.0, INTER_BOLD),
            Role::PageTitle => (40.0, INTER_BOLD),
            Role::Heading => (22.0, INTER_BOLD),
            Role::TopResult => (26.0, INTER_BOLD),
            Role::Brand => (22.0, INTER_BOLD),
            Role::Title => (14.5, INTER_SEMIBOLD),
            Role::Nav => (15.0, INTER),
            Role::NavSelected => (15.0, INTER_SEMIBOLD),
            Role::Button => (14.0, INTER_SEMIBOLD),
            Role::Chip => (13.5, INTER_SEMIBOLD),
            Role::SidebarItem => (13.5, INTER_SEMIBOLD),
            Role::SidebarSub => (12.0, INTER),
            Role::Body | Role::MenuRow => (14.0, INTER),
            Role::Small => (13.0, INTER),
            Role::Byline => (13.5, INTER),
            Role::Time => (13.0, INTER),
            Role::Eyebrow => (12.0, INTER_SEMIBOLD),
            Role::PlayerTitle => (15.0, INTER_SEMIBOLD),
            Role::SettingsRow => (14.5, INTER_SEMIBOLD),
            Role::LyricsBase => (30.0, INTER),
            Role::LyricsActive => (40.0, INTER_SEMIBOLD),
            Role::FsTitle => (20.0, INTER_SEMIBOLD),
            Role::FsArtist => (14.0, INTER),
            Role::Code => (20.0, INTER_SEMIBOLD),
        };
        FontId::new(size, FontFamily::Name(family.into()))
    }
}

/// What widgets need to know about the look this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cx {
    pub theme: UiTheme,
    pub palette: Palette,
    /// Accent of the cover that plays, or the idle accent.
    pub accent: Color32,
    /// The user turned transitions off: everything lands in one frame.
    pub reduce_motion: bool,
}

impl Cx {
    pub fn new(theme: UiTheme, accent: Color32, reduce_motion: bool) -> Self {
        Self {
            theme,
            palette: palette(theme),
            accent,
            reduce_motion,
        }
    }

    /// Accent mixed 10% toward white: seek fill, state dots, playing title.
    pub fn lift(&self) -> Color32 {
        mix(self.accent, rgb(0xFFFFFF), 0.10)
    }

    /// The top of the background gradient: the accent, softened.
    pub fn gradient_top(&self, stronger: bool) -> Color32 {
        let toward_bg = if stronger { 0.35 } else { 0.28 };
        mix(self.accent, self.palette.bg, toward_bg)
    }
}

/// Inter first, then egui's built-in fallbacks for scripts Inter lacks. The
/// system font provider (eframe `system_fonts`) appends real fallbacks on
/// top of this list at run time.
pub fn font_definitions() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    for (name, bytes) in [
        (INTER, INTER_REGULAR_TTF),
        (INTER_MEDIUM, INTER_MEDIUM_TTF),
        (INTER_SEMIBOLD, INTER_SEMIBOLD_TTF),
        (INTER_BOLD, INTER_BOLD_TTF),
        (ICONS, LUCIDE_TTF),
    ] {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    }
    fonts
        .families
        .get_mut(&FontFamily::Proportional)
        .expect("egui always defines the proportional family")
        .insert(0, INTER.to_owned());
    // Each weight answers to its own name, so text asking for it never
    // drops through to whatever the system has. A bolder weight falls back
    // to the regular one, never to another font.
    for name in [INTER, INTER_MEDIUM, INTER_SEMIBOLD, INTER_BOLD] {
        let mut chain = vec![name.to_owned()];
        if name != INTER {
            chain.push(INTER.to_owned());
        }
        fonts.families.insert(FontFamily::Name(name.into()), chain);
    }
    // An icon that is missing must show as missing, not as a letter.
    fonts
        .families
        .insert(FontFamily::Name(ICONS.into()), vec![ICONS.to_owned()]);
    fonts
}

/// Installs the fonts and styles both themes. Call once at start-up.
pub fn install(ctx: &egui::Context) {
    ctx.set_fonts(font_definitions());
    for theme in [Theme::Dark, Theme::Light] {
        let ui_theme = match theme {
            Theme::Dark => UiTheme::Dark,
            Theme::Light => UiTheme::Light,
        };
        let p = palette(ui_theme);
        ctx.style_mut_of(theme, |style| apply_style(style, &p));
    }
}

fn apply_style(s: &mut egui::Style, p: &Palette) {
    let named = |size: f32, family: &str| FontId::new(size, FontFamily::Name(Arc::from(family)));
    s.text_styles = [
        (TextStyle::Small, named(13.0, INTER)),
        (TextStyle::Body, named(14.0, INTER)),
        (TextStyle::Button, named(14.0, INTER_SEMIBOLD)),
        (TextStyle::Heading, named(22.0, INTER_BOLD)),
        (TextStyle::Monospace, FontId::monospace(13.0)),
    ]
    .into();
    s.animation_time = 0.15;
    s.spacing.item_spacing = egui::vec2(8.0, 6.0);
    s.spacing.button_padding = egui::vec2(14.0, 8.0);
    s.spacing.interact_size = egui::vec2(36.0, 28.0);

    let v = &mut s.visuals;
    v.override_text_color = Some(p.text);
    v.window_fill = p.surface;
    v.panel_fill = p.bg;
    v.extreme_bg_color = p.menu;
    v.hyperlink_color = p.text;
    v.warn_fg_color = rgb(0xE8A33D);
    v.error_fg_color = p.danger;
    v.window_corner_radius = 14_u8.into();
    v.menu_corner_radius = 14_u8.into();
    v.window_stroke = Stroke::NONE;
    v.selection.bg_fill = p.glass(0.30);
    v.selection.stroke = Stroke::new(1.0, p.text);

    let w = &mut v.widgets;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.divider());
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.dim);
    for state in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        state.bg_stroke = Stroke::NONE;
        state.corner_radius = 8_u8.into();
        state.fg_stroke = Stroke::new(1.0, p.text);
        state.expansion = 0.0;
    }
    w.inactive.weak_bg_fill = p.glass(INPUT);
    w.inactive.bg_fill = p.glass(BUTTON_HOVER);
    w.hovered.weak_bg_fill = p.glass(BUTTON_HOVER);
    w.hovered.bg_fill = p.glass(BUTTON_HOVER);
    w.active.weak_bg_fill = p.glass(PRESSED);
    w.active.bg_fill = p.glass(PRESSED);
    w.open.weak_bg_fill = p.glass(SELECTED);
    w.open.bg_fill = p.glass(SELECTED);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glass_is_translucent_and_clamped() {
        let p = palette(UiTheme::Dark);
        assert_eq!(p.glass(HOVER).a(), 18);
        assert_eq!(p.glass(2.0), p.glass(1.0));
        assert_eq!(p.glass(-1.0).a(), 0);
    }

    #[test]
    fn dark_zones_darken_and_light_zones_stay_light() {
        let dark = palette(UiTheme::Dark).zone();
        let light = palette(UiTheme::Light).zone();
        assert!(dark.a() > light.a());
        assert_eq!(dark, Color32::from_black_alpha(38));
    }

    #[test]
    fn every_role_has_a_distinct_name_for_the_probe() {
        let names: Vec<&str> = ALL.iter().map(|r| r.name()).collect();
        let mut sorted = names.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), names.len());
    }

    const ALL: [Role; 25] = [
        Role::ArtistName,
        Role::PageTitle,
        Role::Heading,
        Role::TopResult,
        Role::Brand,
        Role::Title,
        Role::Nav,
        Role::NavSelected,
        Role::Button,
        Role::Chip,
        Role::SidebarItem,
        Role::SidebarSub,
        Role::Body,
        Role::MenuRow,
        Role::Small,
        Role::Byline,
        Role::Time,
        Role::Eyebrow,
        Role::PlayerTitle,
        Role::SettingsRow,
        Role::LyricsBase,
        Role::LyricsActive,
        Role::FsTitle,
        Role::FsArtist,
        Role::Code,
    ];
}
