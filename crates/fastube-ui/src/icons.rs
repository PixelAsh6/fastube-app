//! The Lucide icon font, embedded whole. One enum entry per icon listed in
//! `assets/fonts/icons.txt`. To add an icon, add its Lucide name there and a
//! variant here that returns the matching code point; no font tooling.
//!
//! A glyph fills its em square, so drawing it at `size` points draws the icon
//! `size` points wide.

use egui::{Color32, FontFamily, FontId, Rect, Ui};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    ArrowLeft,
    ArrowRight,
    AudioLines,
    Cast,
    Check,
    ChevronDown,
    ChevronLeft,
    ChevronRight,
    ChevronUp,
    CircleAlert,
    CirclePlus,
    Clock,
    Compass,
    Copy,
    Crown,
    Disc3,
    Download,
    Ellipsis,
    ExternalLink,
    FileMusic,
    FolderOpen,
    Gauge,
    GripVertical,
    Headphones,
    Heart,
    History,
    House,
    ImageOff,
    Info,
    Keyboard,
    Library,
    Link,
    ListMusic,
    ListPlus,
    ListVideo,
    LoaderCircle,
    LogOut,
    Maximize,
    MicVocal,
    Minimize,
    Minus,
    Monitor,
    Moon,
    Music,
    Palette,
    PanelLeft,
    Pause,
    Pin,
    Play,
    Plus,
    QrCode,
    Radio,
    RadioTower,
    Repeat,
    Repeat1,
    RotateCw,
    Search,
    Settings,
    Shuffle,
    SkipBack,
    SkipForward,
    Smartphone,
    Speaker,
    Square,
    Sun,
    ThumbsDown,
    Timer,
    Trash2,
    Undo2,
    UserRound,
    UsersRound,
    Volume1,
    Volume2,
    VolumeX,
    Watch,
    X,
}

impl Icon {
    pub const ALL: [Icon; 76] = [
        Icon::ArrowLeft,
        Icon::ArrowRight,
        Icon::AudioLines,
        Icon::Cast,
        Icon::Check,
        Icon::ChevronDown,
        Icon::ChevronLeft,
        Icon::ChevronRight,
        Icon::ChevronUp,
        Icon::CircleAlert,
        Icon::CirclePlus,
        Icon::Clock,
        Icon::Compass,
        Icon::Copy,
        Icon::Crown,
        Icon::Disc3,
        Icon::Download,
        Icon::Ellipsis,
        Icon::ExternalLink,
        Icon::FileMusic,
        Icon::FolderOpen,
        Icon::Gauge,
        Icon::GripVertical,
        Icon::Headphones,
        Icon::Heart,
        Icon::History,
        Icon::House,
        Icon::ImageOff,
        Icon::Info,
        Icon::Keyboard,
        Icon::Library,
        Icon::Link,
        Icon::ListMusic,
        Icon::ListPlus,
        Icon::ListVideo,
        Icon::LoaderCircle,
        Icon::LogOut,
        Icon::Maximize,
        Icon::MicVocal,
        Icon::Minimize,
        Icon::Minus,
        Icon::Monitor,
        Icon::Moon,
        Icon::Music,
        Icon::Palette,
        Icon::PanelLeft,
        Icon::Pause,
        Icon::Pin,
        Icon::Play,
        Icon::Plus,
        Icon::QrCode,
        Icon::Radio,
        Icon::RadioTower,
        Icon::Repeat,
        Icon::Repeat1,
        Icon::RotateCw,
        Icon::Search,
        Icon::Settings,
        Icon::Shuffle,
        Icon::SkipBack,
        Icon::SkipForward,
        Icon::Smartphone,
        Icon::Speaker,
        Icon::Square,
        Icon::Sun,
        Icon::ThumbsDown,
        Icon::Timer,
        Icon::Trash2,
        Icon::Undo2,
        Icon::UserRound,
        Icon::UsersRound,
        Icon::Volume1,
        Icon::Volume2,
        Icon::VolumeX,
        Icon::Watch,
        Icon::X,
    ];

    /// The icon's Lucide name, as in `icons.txt`.
    pub const fn name(self) -> &'static str {
        self.entry().0
    }

    /// Code point in the private use area.
    pub const fn code(self) -> u32 {
        self.entry().1
    }

    pub fn text(self) -> String {
        char::from_u32(self.code())
            .expect("every icon code point is a valid char")
            .to_string()
    }

    pub fn font(size: f32) -> FontId {
        FontId::new(size, FontFamily::Name(crate::theme::ICONS.into()))
    }

    const fn entry(self) -> (&'static str, u32) {
        match self {
            Icon::ArrowLeft => ("arrow-left", 0xE048),
            Icon::ArrowRight => ("arrow-right", 0xE049),
            Icon::AudioLines => ("audio-lines", 0xE55A),
            Icon::Cast => ("cast", 0xE066),
            Icon::Check => ("check", 0xE06C),
            Icon::ChevronDown => ("chevron-down", 0xE06D),
            Icon::ChevronLeft => ("chevron-left", 0xE06E),
            Icon::ChevronRight => ("chevron-right", 0xE06F),
            Icon::ChevronUp => ("chevron-up", 0xE070),
            Icon::CircleAlert => ("circle-alert", 0xE077),
            Icon::CirclePlus => ("circle-plus", 0xE081),
            Icon::Clock => ("clock", 0xE087),
            Icon::Compass => ("compass", 0xE09B),
            Icon::Copy => ("copy", 0xE09E),
            Icon::Crown => ("crown", 0xE1D6),
            Icon::Disc3 => ("disc-3", 0xE494),
            Icon::Download => ("download", 0xE0B2),
            Icon::Ellipsis => ("ellipsis", 0xE0B6),
            Icon::ExternalLink => ("external-link", 0xE0B9),
            Icon::FileMusic => ("file-music", 0xE55E),
            Icon::FolderOpen => ("folder-open", 0xE247),
            Icon::Gauge => ("gauge", 0xE1BF),
            Icon::GripVertical => ("grip-vertical", 0xE0EB),
            Icon::Headphones => ("headphones", 0xE0F1),
            Icon::Heart => ("heart", 0xE0F2),
            Icon::History => ("history", 0xE1F5),
            Icon::House => ("house", 0xE0F5),
            Icon::ImageOff => ("image-off", 0xE1C0),
            Icon::Info => ("info", 0xE0F9),
            Icon::Keyboard => ("keyboard", 0xE284),
            Icon::Library => ("library", 0xE100),
            Icon::Link => ("link", 0xE102),
            Icon::ListMusic => ("list-music", 0xE2E0),
            Icon::ListPlus => ("list-plus", 0xE23F),
            Icon::ListVideo => ("list-video", 0xE2E2),
            Icon::LoaderCircle => ("loader-circle", 0xE10A),
            Icon::LogOut => ("log-out", 0xE10E),
            Icon::Maximize => ("maximize", 0xE112),
            Icon::MicVocal => ("mic-vocal", 0xE349),
            Icon::Minimize => ("minimize", 0xE11A),
            Icon::Minus => ("minus", 0xE11C),
            Icon::Monitor => ("monitor", 0xE11D),
            Icon::Moon => ("moon", 0xE11E),
            Icon::Music => ("music", 0xE122),
            Icon::Palette => ("palette", 0xE1DD),
            Icon::PanelLeft => ("panel-left", 0xE12A),
            Icon::Pause => ("pause", 0xE12E),
            Icon::Pin => ("pin", 0xE259),
            Icon::Play => ("play", 0xE13C),
            Icon::Plus => ("plus", 0xE13D),
            Icon::QrCode => ("qr-code", 0xE1DF),
            Icon::Radio => ("radio", 0xE142),
            Icon::RadioTower => ("radio-tower", 0xE404),
            Icon::Repeat => ("repeat", 0xE146),
            Icon::Repeat1 => ("repeat-1", 0xE1FD),
            Icon::RotateCw => ("rotate-cw", 0xE149),
            Icon::Search => ("search", 0xE151),
            Icon::Settings => ("settings", 0xE154),
            Icon::Shuffle => ("shuffle", 0xE15E),
            Icon::SkipBack => ("skip-back", 0xE15F),
            Icon::SkipForward => ("skip-forward", 0xE160),
            Icon::Smartphone => ("smartphone", 0xE163),
            Icon::Speaker => ("speaker", 0xE166),
            Icon::Square => ("square", 0xE167),
            Icon::Sun => ("sun", 0xE178),
            Icon::ThumbsDown => ("thumbs-down", 0xE189),
            Icon::Timer => ("timer", 0xE1E0),
            Icon::Trash2 => ("trash-2", 0xE18E),
            Icon::Undo2 => ("undo-2", 0xE2A1),
            Icon::UserRound => ("user-round", 0xE468),
            Icon::UsersRound => ("users-round", 0xE46E),
            Icon::Volume1 => ("volume-1", 0xE1AA),
            Icon::Volume2 => ("volume-2", 0xE1AB),
            Icon::VolumeX => ("volume-x", 0xE1AC),
            Icon::Watch => ("watch", 0xE1AD),
            Icon::X => ("x", 0xE1B2),
        }
    }
}

/// Paints `icon` centred in `rect`, reserving nothing and sensing nothing.
pub fn paint_at(ui: &Ui, rect: Rect, icon: Icon, size: f32, color: Color32) {
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        icon.text(),
        Icon::font(size),
        color,
    );
}

/// Reserves a `hit` x `hit` square and paints a `glyph` point icon in its
/// middle. For icons that are only decoration.
pub fn paint(ui: &mut Ui, hit: f32, icon: Icon, glyph: f32, color: Color32) -> Rect {
    let (_, rect) = ui.allocate_space(egui::vec2(hit, hit));
    paint_at(ui, rect, icon, glyph, color);
    rect
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_enum_and_the_icon_list_stay_in_sync() {
        let mut listed: Vec<&str> = include_str!("../assets/fonts/icons.txt")
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .collect();
        let mut coded: Vec<&str> = Icon::ALL.iter().map(|icon| icon.name()).collect();
        listed.sort_unstable();
        coded.sort_unstable();
        assert_eq!(listed, coded);
    }

    #[test]
    fn every_code_point_is_in_the_private_use_area() {
        for icon in Icon::ALL {
            assert!((0xE000..=0xF8FF).contains(&icon.code()), "{}", icon.name());
        }
    }
}
