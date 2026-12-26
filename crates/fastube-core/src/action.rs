//! What the UI asks the app to do. The UI only renders and emits these; the
//! app decides how they happen.

use std::time::Duration;

use crate::domain::{Card, Suggestion, Track};
use crate::model::{JamMode, JamPermissions, LibraryTab, LyricsAlign, LyricsSize, Page, UiTheme};
use crate::queue::Repeat;
use crate::settings::DownloadFormat;

/// A pane of the settings sheet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SettingsPane {
    Account,
    Appearance,
    Performance,
    Playback,
    Sound,
    Lyrics,
    Downloads,
    General,
    Shortcuts,
    #[default]
    About,
}

/// How the account rates a track.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Rating {
    Like,
    Dislike,
    /// Removes the rating.
    Unrated,
}

/// Jam and Connect intents. The app routes them to the session provider
/// (demo now, the relay later).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionCommand {
    /// Name others see.
    SetName(String),
    /// Text typed in the join-code field.
    SetJoinCode(String),
    Host,
    Join(String),
    Leave,
    SetMode(JamMode),
    SetPermissions(JamPermissions),
    /// Hand the speaker role to one of the user's devices.
    PlayHere(String),
    /// Start looking for a phone or watch to pair.
    StartPairing,
}

/// A persisted preference the UI changed.
#[derive(Clone, Debug, PartialEq)]
pub enum Setting {
    Theme(UiTheme),
    SidebarWidth(f32),
    SidebarCollapsed(bool),
    QueueWidth(f32),
    ShowIdleBar(bool),
    AccentTint(Option<String>),
    ShowArtistColumn(bool),
    LyricsSize(LyricsSize),
    LyricsAlign(LyricsAlign),
    LyricsOffset(Duration),
    AnimationFps(u32),
    LyricsFps(u32),
    ReduceMotion(bool),
    RadioAutoplay(bool),
    /// Seconds of overlap between tracks; zero turns it off.
    Crossfade(f32),
    Normalize(bool),
    SkipSilence(bool),
    DownloadFormat(DownloadFormat),
    DownloadFolder(String),
    /// Stop after the current track.
    SleepAtEndOfTrack,
    SleepAfter(Duration),
    CancelSleep,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    // Transport
    TogglePlay,
    /// Stop playback and return to the idle state.
    Stop,
    Next,
    Previous,
    /// Absolute position in the current track.
    SeekTo(Duration),
    /// Signed offset in seconds.
    SeekBy(f32),
    /// Linear volume, 0..1.
    SetVolume(f32),
    ToggleMute,
    ToggleShuffle,
    /// Off -> All -> One -> Off.
    CycleRepeat,
    SetRepeat(Repeat),

    // Starting playback
    Play {
        tracks: Vec<Track>,
        start: usize,
    },
    PlayShuffled {
        tracks: Vec<Track>,
    },
    /// A playlist, album, mix, mood or artist card.
    PlayCard {
        card: Card,
        shuffle: bool,
    },
    /// Radio from a track, or from a playlist / mix id.
    StartRadio {
        track: Option<Track>,
        playlist_id: Option<String>,
    },

    // Queue
    /// Play the n-th upcoming track now.
    JumpTo(usize),
    PlayNext(Track),
    AddToQueue(Vec<Track>),
    RemoveFromQueue(Vec<usize>),
    MoveInQueue {
        from: usize,
        to: usize,
    },
    ClearQueue,

    // Account
    Rate {
        track_id: String,
        rating: Rating,
    },
    /// Creates the playlist when `playlist_id` is None.
    SaveToPlaylist {
        playlist_id: Option<String>,
        name: String,
        tracks: Vec<Track>,
    },
    RemoveFromPlaylist {
        playlist_id: String,
        tracks: Vec<String>,
    },
    Download {
        tracks: Vec<Track>,
        card: Option<Card>,
    },
    OpenDownloadsFolder,

    // Navigation and search
    Go(Page),
    Back,
    Forward,
    Reload,
    /// Text typed in the search field; the app fetches suggestions.
    TypeSearch(String),
    RunSearch {
        query: String,
    },
    PickSuggestion(Suggestion),
    /// Switches the Library page to a tab without pushing history.
    LibraryTab(LibraryTab),

    // Shell
    ToggleQueue,
    ToggleLyrics,
    ClosePanel,
    ToggleFullscreen,
    ToggleDevices,
    OpenSettings(Option<SettingsPane>),
    /// Closes the settings sheet, a dialog or the devices popover.
    CloseOverlay,
    /// Shows the jam room's QR code over the whole window.
    ShowJamQr,
    /// Returns from the whole-window QR code to the devices popover.
    HideJamQr,

    // Devices, Connect, Jam
    SelectOutput(String),
    Session(SessionCommand),

    // Settings
    Set(Setting),
    ClearArtCache,
    SignOut,

    // Misc
    CopyText(String),
    OpenUrl(String),
    Undo,
    DismissToast,
}
