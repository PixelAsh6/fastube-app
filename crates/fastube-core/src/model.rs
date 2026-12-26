//! The app model the UI renders from, and the UI preferences it reads.
//!
//! The app owns a `Model`, keeps it current from the worker and the audio
//! engine, and hands the UI a shared reference every frame. The UI returns
//! [`crate::Action`] values instead of mutating anything.

use std::time::Duration;

use crate::domain::{
    Account, Artist, ArtistPage, Card, Collection, Download, Lyrics, PlaylistSummary, SearchResult,
    Shelf, Suggestion, Track,
};
use crate::queue::Repeat;

/// Playback state as the UI sees it this frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Player {
    pub current: Option<Track>,
    /// Length of the current track; zero until the decoder reported it.
    pub duration: Duration,
    pub position: Duration,
    pub playing: bool,
    /// A play request is in flight for the track shown in `current`.
    pub loading: bool,
    pub volume: f32,
    pub muted: bool,
    pub shuffle: bool,
    pub repeat: Repeat,
}

impl Default for Player {
    fn default() -> Self {
        Self {
            current: None,
            duration: Duration::ZERO,
            position: Duration::ZERO,
            playing: false,
            loading: false,
            volume: 0.62,
            muted: false,
            shuffle: false,
            repeat: Repeat::Off,
        }
    }
}

impl Player {
    /// Position as a 0..1 fraction of the track.
    pub fn progress(&self) -> f32 {
        if self.duration.is_zero() {
            0.0
        } else {
            (self.position.as_secs_f32() / self.duration.as_secs_f32()).clamp(0.0, 1.0)
        }
    }
}

/// What plays after the current track. Played tracks leave this list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Queue {
    pub upcoming: Vec<Track>,
    /// Index of the first entry the radio added; equal to `upcoming.len()`
    /// when the user queued everything by hand.
    pub autoplay_from: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LibraryTab {
    #[default]
    Playlists,
    Songs,
    Albums,
    Artists,
    History,
    Downloads,
}

impl LibraryTab {
    pub fn label(self) -> &'static str {
        match self {
            LibraryTab::Playlists => "Playlists",
            LibraryTab::Songs => "Songs",
            LibraryTab::Albums => "Albums",
            LibraryTab::Artists => "Artists",
            LibraryTab::History => "History",
            LibraryTab::Downloads => "Downloads",
        }
    }

    pub const ALL: [LibraryTab; 6] = [
        LibraryTab::Playlists,
        LibraryTab::Songs,
        LibraryTab::Albums,
        LibraryTab::Artists,
        LibraryTab::History,
        LibraryTab::Downloads,
    ];
}

/// Where the content area is. Identifies the page; the page's data lives in
/// the matching field of [`Model`].
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Page {
    Home,
    Explore,
    Library(LibraryTab),
    /// A playlist (bare id or "LM" for liked songs) or an album (MPREb id).
    Collection {
        id: String,
    },
    Artist {
        id: String,
    },
    Search {
        query: String,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Nav {
    pub page: Option<Page>,
    pub can_back: bool,
    pub can_forward: bool,
}

/// Something loaded from the network.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Loadable<T> {
    /// Not requested yet.
    #[default]
    Idle,
    Loading,
    Ready(T),
    Failed(String),
}

impl<T> Loadable<T> {
    pub fn data(&self) -> Option<&T> {
        match self {
            Loadable::Ready(t) => Some(t),
            _ => None,
        }
    }

    pub fn is_loading(&self) -> bool {
        matches!(self, Loadable::Loading)
    }

    /// Stale data may stay on screen while a reload runs.
    pub fn failed(&self) -> Option<&str> {
        match self {
            Loadable::Failed(e) => Some(e.as_str()),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SearchScope {
    #[default]
    All,
    Songs,
    Albums,
    Artists,
    Playlists,
    Videos,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SearchState {
    /// Text in the search field.
    pub text: String,
    pub suggestions: Vec<Suggestion>,
    /// Suggestion highlighted with the arrow keys.
    pub selected: Option<usize>,
    pub results: Loadable<SearchResult>,
    pub scope: SearchScope,
}

impl Default for SearchState {
    fn default() -> Self {
        Self {
            text: String::new(),
            suggestions: Vec::new(),
            selected: None,
            results: Loadable::Idle,
            scope: SearchScope::All,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LyricsStatus {
    /// Nothing is playing.
    #[default]
    Idle,
    Loading,
    Ready,
    NotFound,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LyricsState {
    pub status: LyricsStatus,
    pub lyrics: Option<Lyrics>,
    /// Per-song timing nudge the user set.
    pub offset: Duration,
}

impl Default for LyricsState {
    fn default() -> Self {
        Self {
            status: LyricsStatus::Idle,
            lyrics: None,
            offset: Duration::ZERO,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DeviceKind {
    #[default]
    Pc,
    Phone,
    Watch,
    Speaker,
}

/// One audio output of this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    pub pinned: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DeviceRole {
    /// Shows what plays and controls it.
    #[default]
    Remote,
    /// Produces the sound.
    Speaker,
}

/// One of the user's own devices in a Connect session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub kind: DeviceKind,
    pub role: DeviceRole,
    pub avatar: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum JamMode {
    /// One device plays; everyone else controls it.
    #[default]
    Party,
    /// Everyone listens on their own device, in sync.
    Online,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JamPermissions {
    pub add_songs: bool,
    pub control_playback: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub id: String,
    pub name: String,
    pub avatar: Option<String>,
    pub is_host: bool,
    pub is_you: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Room {
    pub code: String,
    pub invite_url: String,
    pub is_host: bool,
    pub mode: JamMode,
    pub permissions: JamPermissions,
    pub members: Vec<Member>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum JamStatus {
    /// No room.
    #[default]
    Out,
    Joining,
    In,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JamState {
    pub status: JamStatus,
    /// Name others in the room see.
    pub your_name: String,
    /// Text in the join-code field.
    pub join_code: String,
    pub room: Option<Room>,
}

impl Default for JamState {
    fn default() -> Self {
        Self {
            status: JamStatus::Out,
            your_name: String::new(),
            join_code: String::new(),
            room: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Devices {
    pub outputs: Vec<OutputDevice>,
    pub active_output: Option<String>,
    /// Whether the output list was asked for this session.
    pub outputs_known: bool,
    pub connect: Vec<Device>,
    pub jam: JamState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToastAction {
    Undo,
    OpenFolder(String),
}

/// One transient message above the player bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toast {
    pub id: u64,
    pub text: String,
    pub action: Option<ToastAction>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LyricsSize {
    #[default]
    Medium,
    Small,
    Large,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LyricsAlign {
    #[default]
    Left,
    Center,
}

/// Theme the UI draws in. "Follow the system" is resolved by the app.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UiTheme {
    #[default]
    Dark,
    Light,
}

/// Preferences the layout depends on. Mirrors fields of `Settings`; the app
/// writes changes back when the UI emits `Action::Set`.
#[derive(Clone, Debug, PartialEq)]
pub struct UiPrefs {
    pub theme: UiTheme,
    pub sidebar_width: f32,
    pub sidebar_collapsed: bool,
    pub queue_width: f32,
    pub show_idle_bar: bool,
    /// Hex colour driving the idle gradient; None = brand purple.
    pub accent_tint: Option<String>,
    pub show_artist_column: bool,
    pub lyrics_size: LyricsSize,
    pub lyrics_align: LyricsAlign,
}

impl Default for UiPrefs {
    fn default() -> Self {
        Self {
            theme: UiTheme::Dark,
            sidebar_width: 236.0,
            sidebar_collapsed: false,
            queue_width: 340.0,
            show_idle_bar: false,
            accent_tint: None,
            show_artist_column: true,
            lyrics_size: LyricsSize::Medium,
            lyrics_align: LyricsAlign::Left,
        }
    }
}

/// Frame-rate settings from the Performance pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Perf {
    /// Animation frame rate for the whole window.
    pub animation_fps: u32,
    /// Frame rate of the lyrics sweep in the fullscreen view.
    pub lyrics_fps: u32,
    /// No transitions; everything lands in one frame.
    pub reduce_motion: bool,
}

impl Default for Perf {
    fn default() -> Self {
        Self {
            animation_fps: 60,
            lyrics_fps: 60,
            reduce_motion: false,
        }
    }
}

impl Perf {
    /// Seconds between animation frames at the configured rate.
    pub fn animation_frame_time(&self) -> Duration {
        Duration::from_secs_f64(1.0 / self.animation_fps.clamp(15, 240) as f64)
    }

    pub fn lyrics_frame_time(&self) -> Duration {
        Duration::from_secs_f64(1.0 / self.lyrics_fps.clamp(15, 240) as f64)
    }
}

/// The whole state the UI draws from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Model {
    pub player: Player,
    pub queue: Queue,
    pub nav: Nav,
    pub home: Loadable<Vec<Shelf>>,
    pub explore: Loadable<Vec<Shelf>>,
    pub library_playlists: Vec<PlaylistSummary>,
    pub library_albums: Loadable<Vec<Card>>,
    pub library_artists: Loadable<Vec<Card>>,
    pub liked_songs: Loadable<Vec<Track>>,
    pub history: Loadable<Vec<Track>>,
    pub downloads: Vec<Download>,
    pub collection: Loadable<Collection>,
    pub artist: Loadable<ArtistPage>,
    pub search: SearchState,
    pub account: Option<Account>,
    pub lyrics: LyricsState,
    pub devices: Devices,
    /// Video ids the account liked.
    pub liked: Vec<String>,
    pub prefs: UiPrefs,
    pub perf: Perf,
    pub toast: Option<Toast>,
}

impl Model {
    /// The open collection page, when loaded.
    pub fn collection(&self) -> Option<&Collection> {
        self.collection.data()
    }

    pub fn artist_page(&self) -> Option<&ArtistPage> {
        self.artist.data()
    }

    /// All tracks of the open collection, or an empty slice.
    pub fn collection_tracks(&self) -> &[Track] {
        self.collection().map_or(&[], |c| c.tracks.as_slice())
    }

    pub fn is_liked(&self, id: &str) -> bool {
        self.liked.iter().any(|l| l == id)
    }

    pub fn owner_name(&self) -> Option<&str> {
        self.account.as_ref().map(|a| a.name.as_str())
    }
}

/// Format a duration as m:ss (h:mm:ss past the hour).
pub fn format_time(d: Duration) -> String {
    let s = d.as_secs();
    let (h, m, sec) = (s / 3600, (s % 3600) / 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{sec:02}")
    } else {
        format!("{m}:{sec:02}")
    }
}

/// "17 hr, 36 min" style length for a whole list.
pub fn format_total(d: Duration) -> String {
    let m = d.as_secs() / 60;
    let (h, m) = (m / 60, m % 60);
    if h > 0 {
        format!("{h} hr {m} min")
    } else {
        format!("{m} min")
    }
}

/// A sample model for the design lab and tests: every field filled with
/// plausible data so each screen can be rendered without the network.
pub fn sample_model() -> Model {
    use crate::domain::{Album as Alb, CardKind, MediaItem, ShelfKind};

    let covers: [(&str, f32); 8] = [
        (
            "https://lh3.googleusercontent.com/cover0=w544-h544-l90-rj",
            1.0,
        ),
        (
            "https://lh3.googleusercontent.com/cover1=w544-h544-l90-rj",
            1.0,
        ),
        (
            "https://lh3.googleusercontent.com/cover2=w544-h544-l90-rj",
            1.0,
        ),
        (
            "https://lh3.googleusercontent.com/cover3=w544-h544-l90-rj",
            1.0,
        ),
        (
            "https://lh3.googleusercontent.com/cover4=w544-h544-l90-rj",
            1.0,
        ),
        (
            "https://lh3.googleusercontent.com/cover5=w544-h544-l90-rj",
            1.0,
        ),
        (
            "https://lh3.googleusercontent.com/cover6=w544-h544-l90-rj",
            1.0,
        ),
        (
            "https://lh3.googleusercontent.com/cover7=w544-h544-l90-rj",
            1.0,
        ),
    ];
    let cover = |i: usize| {
        let (url, aspect) = covers[i % covers.len()];
        Some(crate::domain::Cover {
            url: url.to_owned(),
            aspect,
        })
    };

    let titles = [
        ("E marfă tare", "Alex Velea", "E marfă tare", 200),
        (
            "Bury the Light - Vergil's battle theme from Devil May Cry 5",
            "Casey Edwards",
            "Devil May Cry 5",
            334,
        ),
        ("VALIDARE", "Oscar, IDK & Yakki", "VALIDARE", 186),
        (
            "Undeva în Balkani (feat. George Hora)",
            "Puya",
            "Românisme - Partea I",
            254,
        ),
        ("In lipsa mea", "Smiley & Uzzi", "In lipsa mea", 239),
        ("Death Blooms", "Mudvayne", "L.D. 50", 300),
        ("Arme (Radio Edit) (feat. What's UP)", "Amna", "Arme", 215),
        (
            "Change (feat. Kamelia & George Hora)",
            "Puya",
            "Românisme - Partea II",
            231,
        ),
        ("Ok Okey (feat. Ian)", "Oscar", "Ok Okey", 207),
        ("holy", "OSCAR & Alex Bittman", "holy", 210),
        ("Droguri Sau Vise II", "Oscar", "Înapoi La Viață", 197),
        ("Vremuri Bune", "Puya", "Românisme - Partea I", 246),
    ];
    let tracks: Vec<Track> = titles
        .iter()
        .enumerate()
        .map(|(i, (title, artist, album, secs))| Track {
            id: format!("sample{i:011}"),
            title: (*title).to_owned(),
            artists: artist
                .split(" & ")
                .map(|a| Artist {
                    id: Some(format!("UC{a}")),
                    name: a.trim().to_owned(),
                })
                .collect(),
            album: Some(Alb {
                id: Some(format!("MPREb_sample{i}")),
                title: (*album).to_owned(),
            }),
            duration: Some(Duration::from_secs(*secs)),
            cover: cover(i),
            explicit: i % 5 == 1,
            kind: if i == 6 {
                crate::domain::TrackKind::Video
            } else {
                crate::domain::TrackKind::Song
            },
            number: None,
            downloaded: i % 4 == 0,
        })
        .collect();

    let card = |i: usize, kind: CardKind, title: &str, subtitle: &str| {
        MediaItem::Card(Card {
            id: match kind {
                CardKind::Artist => format!("UC_sample{i}"),
                CardKind::Playlist => format!("VL_sample{i}"),
                CardKind::Mix => format!("RDAMVM_sample{i}"),
                _ => format!("MPREb_card{i}"),
            },
            kind,
            title: title.to_owned(),
            subtitle: subtitle.to_owned(),
            cover: cover(i + 3),
            explicit: i % 6 == 2,
        })
    };
    let card_titles = [
        ("Vibe: Clean & Feel-Good", CardKind::Mix, "YouTube Music"),
        ("Memandu tgh malam", CardKind::Playlist, "Bwaa"),
        ("90s rock hits", CardKind::Playlist, "Gabriel Goodman"),
        ("Old school rap", CardKind::Playlist, "Mr.Miyagido"),
        ("Oldies heavy bag", CardKind::Playlist, "A. Lee"),
        ("Vremuri Bune", CardKind::Playlist, "PixelAsh"),
        ("Trap", CardKind::Playlist, "PixelAsh"),
        ("Electro0 & H4rd$tyle", CardKind::Playlist, "PixelAsh"),
        ("PUIA PUIA One", CardKind::Album, "Puya"),
        ("PUIA PUIA Two", CardKind::Album, "Puya"),
        ("Oscar", CardKind::Artist, "2 hours"),
        ("I.A.N.", CardKind::Artist, "47 minutes"),
    ];
    let cards: Vec<MediaItem> = card_titles
        .iter()
        .enumerate()
        .map(|(i, (t, kind, s))| card(i, *kind, t, s))
        .collect();

    let shelves = vec![
        Shelf {
            title: "Listen again".into(),
            eyebrow: String::new(),
            kind: ShelfKind::Grid,
            items: cards.clone(),
        },
        Shelf {
            title: "Song mixes".into(),
            eyebrow: String::new(),
            kind: ShelfKind::SongList,
            items: tracks
                .iter()
                .take(12)
                .cloned()
                .map(MediaItem::Track)
                .collect(),
        },
        Shelf {
            title: "Throwbacks".into(),
            eyebrow: "Classics from every decade".into(),
            kind: ShelfKind::Grid,
            items: cards.iter().rev().cloned().collect(),
        },
        Shelf {
            title: "New music videos".into(),
            eyebrow: String::new(),
            kind: ShelfKind::VideoCards,
            items: tracks[6..11]
                .iter()
                .cloned()
                .map(MediaItem::Track)
                .collect(),
        },
        Shelf {
            title: "Moods & genres".into(),
            eyebrow: String::new(),
            kind: ShelfKind::Chips,
            items: [
                "Reggae & caribbean",
                "Focus",
                "R&B & soul",
                "1980s",
                "Sad",
                "Christmas",
            ]
            .iter()
            .enumerate()
            .map(|(i, m)| card(i, CardKind::Mood, m, ""))
            .collect(),
        },
    ];

    let playlists: Vec<PlaylistSummary> = [
        ("LM", "Liked Music"),
        ("PL_a", "Trap"),
        ("PL_b", "Vremuri Bune"),
        ("PL_c", "Vremuri Bune"),
        ("PL_d", "Electro0 & H4rd$tyle"),
        ("PL_e", "Ash | Metal & Breakcore"),
    ]
    .iter()
    .enumerate()
    .map(|(i, (id, title))| PlaylistSummary {
        id: (*id).to_owned(),
        title: (*title).to_owned(),
        cover: cover(i + 2),
    })
    .collect();

    let total: Duration = tracks.iter().filter_map(|t| t.duration).sum();
    let collection = Collection {
        id: "VL_sample".into(),
        kind: crate::domain::CollectionKind::Playlist,
        title: "Vremuri Bune".into(),
        owner: Some(Artist {
            id: Some("UC_pixelash".into()),
            name: "PixelAsh".into(),
        }),
        cover: cover(11),
        track_count: Some(287),
        total_duration: Some(total),
        tracks: tracks.clone(),
    };

    let artist_page = ArtistPage {
        id: "UC_sample11".into(),
        name: "Oscar".into(),
        description: Some("Oscar is a Romanian rapper and producer known for a dark, melodic sound and for the long-running Înapoi La Viață series.".into()),
        subscribers: Some("1.4M".into()),
        banner: Some(crate::domain::Cover { url: "https://lh3.googleusercontent.com/banner=w2560-h1440-l90-rj".into(), aspect: 16.0 / 9.0 }),
        top_tracks: tracks[6..11].to_vec(),
        shelves: vec![
            ("Albums".to_owned(), cards[8..10].iter().filter_map(|m| match m { MediaItem::Card(c) => Some(c.clone()), _ => None }).collect()),
            ("Singles".to_owned(), cards[8..10].iter().filter_map(|m| match m { MediaItem::Card(c) => Some(c.clone()), _ => None }).collect()),
        ],
    };

    let search = SearchState {
        text: "queen".into(),
        suggestions: Vec::new(),
        selected: None,
        results: Loadable::Ready(SearchResult {
            query: "queen".into(),
            top: Some(Card {
                id: "UC_queen".into(),
                kind: CardKind::Artist,
                title: "Queen".into(),
                subtitle: "58.7M subscribers".into(),
                cover: cover(4),
                explicit: false,
            }),
            songs: tracks[0..5].to_vec(),
            videos: tracks[6..9].to_vec(),
            albums: cards[8..12]
                .iter()
                .filter_map(|m| match m {
                    MediaItem::Card(c) if c.kind == CardKind::Album => Some(c.clone()),
                    _ => None,
                })
                .collect(),
            artists: cards[10..12]
                .iter()
                .filter_map(|m| match m {
                    MediaItem::Card(c) => Some(c.clone()),
                    _ => None,
                })
                .collect(),
            playlists: cards[0..4]
                .iter()
                .filter_map(|m| match m {
                    MediaItem::Card(c) => Some(c.clone()),
                    _ => None,
                })
                .collect(),
        }),
        scope: SearchScope::All,
    };

    let lyric_lines = [
        (0, "Nici vara, nici toamna, nici iarna, nici primăvara, boy"),
        (9, "De la mine, mergem direct în club"),
        (17, "Atitudine și stil made in Hollywood"),
        (24, "În club foială mare, fetele ard ca un vulcan"),
        (
            31,
            "Nici n-am intrat bine și văd la masă pe Pacha Man (c'mon!)",
        ),
        (39, "Înconjurat de sticle, multe țipe, multe pipe"),
        (46, "Și lumea se distrează și-ncepe să țipe"),
        (52, "Suntem sufletul petrecerii"),
    ];
    let lyrics = Lyrics::Synced(
        lyric_lines
            .iter()
            .map(|(s, t)| crate::domain::LyricLine {
                start: Duration::from_secs(*s),
                text: (*t).to_owned(),
            })
            .collect(),
    );

    Model {
        player: Player {
            current: Some(tracks[10].clone()),
            duration: Duration::from_secs(197),
            position: Duration::from_secs(42),
            playing: true,
            loading: false,
            volume: 0.62,
            muted: false,
            shuffle: true,
            repeat: Repeat::All,
        },
        queue: Queue {
            upcoming: tracks[0..10].to_vec(),
            autoplay_from: 7,
        },
        nav: Nav {
            page: Some(Page::Home),
            can_back: true,
            can_forward: false,
        },
        home: Loadable::Ready(shelves.clone()),
        explore: Loadable::Ready(vec![
            Shelf {
                title: "New albums & singles".into(),
                eyebrow: String::new(),
                kind: ShelfKind::Grid,
                items: cards.clone(),
            },
            shelves[1].clone(),
        ]),
        library_playlists: playlists.clone(),
        library_albums: Loadable::Ready(
            cards
                .iter()
                .filter_map(|m| match m {
                    MediaItem::Card(c) if c.kind == CardKind::Album => Some(c.clone()),
                    _ => None,
                })
                .collect(),
        ),
        library_artists: Loadable::Ready(
            cards
                .iter()
                .filter_map(|m| match m {
                    MediaItem::Card(c) if c.kind == CardKind::Artist => Some(c.clone()),
                    _ => None,
                })
                .collect(),
        ),
        liked_songs: Loadable::Ready(tracks.clone()),
        history: Loadable::Ready(tracks[3..9].to_vec()),
        downloads: tracks
            .iter()
            .take(3)
            .map(|t| Download {
                track: t.clone(),
                path: format!("C:\\Users\\PixelAsh\\Music\\FasTUBE\\{}.m4a", t.id),
            })
            .collect(),
        collection: Loadable::Ready(collection),
        artist: Loadable::Ready(artist_page),
        search,
        account: Some(Account {
            name: "PixelAsh".into(),
            avatar: cover(13),
        }),
        lyrics: LyricsState {
            status: LyricsStatus::Ready,
            lyrics: Some(lyrics),
            offset: Duration::ZERO,
        },
        devices: Devices {
            outputs: vec![
                OutputDevice {
                    id: "wasapi_default".into(),
                    name: "System default".into(),
                    is_default: true,
                    pinned: false,
                },
                OutputDevice {
                    id: "wasapi_speakers".into(),
                    name: "Speakers (Realtek(R) Audio)".into(),
                    is_default: false,
                    pinned: true,
                },
                OutputDevice {
                    id: "wasapi_headphones".into(),
                    name: "Headphones (WH-1000XM4 Stereo)".into(),
                    is_default: false,
                    pinned: false,
                },
            ],
            active_output: Some("wasapi_speakers".into()),
            outputs_known: true,
            connect: vec![
                Device {
                    id: "phone".into(),
                    name: "realme 10 Pro".into(),
                    kind: DeviceKind::Phone,
                    role: DeviceRole::Remote,
                    avatar: None,
                },
                Device {
                    id: "watch".into(),
                    name: "Galaxy Watch6 Classic".into(),
                    kind: DeviceKind::Watch,
                    role: DeviceRole::Remote,
                    avatar: None,
                },
            ],
            jam: JamState {
                status: JamStatus::In,
                your_name: "PixelAsh".into(),
                join_code: String::new(),
                room: Some(Room {
                    code: "K7XQ2M".into(),
                    invite_url: "fastube://jam?c=K7XQ2M".into(),
                    is_host: true,
                    mode: JamMode::Party,
                    permissions: JamPermissions {
                        add_songs: true,
                        control_playback: true,
                    },
                    members: vec![
                        Member {
                            id: "pc".into(),
                            name: "PixelAsh".into(),
                            avatar: Some(covers[5].0.to_owned()),
                            is_host: true,
                            is_you: true,
                        },
                        Member {
                            id: "m1".into(),
                            name: "Andrei".into(),
                            avatar: Some(covers[6].0.to_owned()),
                            is_host: false,
                            is_you: false,
                        },
                        Member {
                            id: "m2".into(),
                            name: "ioana_m".into(),
                            avatar: None,
                            is_host: false,
                            is_you: false,
                        },
                        Member {
                            id: "m3".into(),
                            name: "Vlad".into(),
                            avatar: None,
                            is_host: false,
                            is_you: false,
                        },
                    ],
                }),
            },
        },
        liked: vec![tracks[1].id.clone(), tracks[4].id.clone()],
        prefs: UiPrefs::default(),
        perf: Perf::default(),
        toast: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_is_a_fraction_and_safe_before_the_length_is_known() {
        let mut p = Player::default();
        assert_eq!(p.progress(), 0.0);
        p.duration = Duration::from_secs(200);
        p.position = Duration::from_secs(50);
        assert_eq!(p.progress(), 0.25);
        p.position = Duration::from_secs(500);
        assert_eq!(p.progress(), 1.0);
    }

    #[test]
    fn times_format_like_a_player() {
        assert_eq!(format_time(Duration::from_secs(5)), "0:05");
        assert_eq!(format_time(Duration::from_secs(215)), "3:35");
        assert_eq!(format_time(Duration::from_secs(3661)), "1:01:01");
        assert_eq!(
            format_total(Duration::from_secs(3600 * 17 + 36 * 60)),
            "17 hr 36 min"
        );
        assert_eq!(format_total(Duration::from_secs(5 * 60)), "5 min");
    }

    #[test]
    fn frame_times_follow_the_rate_and_stay_sane() {
        let p = Perf {
            animation_fps: 60,
            lyrics_fps: 0,
            reduce_motion: false,
        };
        let frame = p.animation_frame_time();
        assert!(frame > Duration::from_millis(16) && frame < Duration::from_millis(17));
        // Zero and absurd rates clamp to the supported range.
        let clamped = p.lyrics_frame_time();
        assert!(clamped >= Duration::from_millis(66) && clamped < Duration::from_millis(67));
    }

    #[test]
    fn the_sample_model_is_complete() {
        let m = sample_model();
        assert!(m.player.current.is_some());
        assert_eq!(m.home.data().map(Vec::len), Some(5));
        assert!(m.collection().is_some() && m.artist_page().is_some());
        assert!(m.devices.jam.room.is_some());
        assert_eq!(m.lyrics.status, LyricsStatus::Ready);
    }
}
