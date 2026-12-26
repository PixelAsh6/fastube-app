//! Domain model: what the UI renders from. Plain data, no I/O.
//!
//! The parse layer in `fastube-ytm` speaks YouTube's shapes (`SearchCard`
//! and friends). Everything the UI sees goes through these types instead, so
//! a row never has to split a display string to find the artist, and a
//! thumbnail is never fetched bigger than the place it is drawn in.

use std::borrow::Cow;
use std::fmt::Write as _;
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// One artist credit, with the channel id when YouTube sent one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Artist {
    pub id: Option<String>,
    pub name: String,
}

/// An album reference, with its browse id when YouTube sent one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Album {
    pub id: Option<String>,
    pub title: String,
}

/// Album art: a source url at any size plus its width / height ratio.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cover {
    pub url: String,
    /// width / height of the source image.
    pub aspect: f32,
}

impl Cover {
    pub fn square(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            aspect: 1.0,
        }
    }

    pub fn wide(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            aspect: 16.0 / 9.0,
        }
    }

    /// The url to fetch for something drawn `px` pixels on a side: the
    /// smallest bucket that still covers it, so a 40 px thumb never downloads
    /// the 544 px original.
    pub fn url_for(&self, px: f32) -> Cow<'_, str> {
        sized_url(&self.url, bucket_for(px))
    }
}

/// Cover fetch sizes. Smaller than the next one means a refetch on resize,
/// larger than needed wastes memory and traffic.
pub const COVER_BUCKETS: [u32; 9] = [60, 120, 180, 240, 360, 544, 720, 960, 1200];

/// The first bucket at least `px` wide (the largest one past the end).
pub fn bucket_for(px: f32) -> u32 {
    let need = px.ceil().max(1.0) as u32;
    COVER_BUCKETS
        .iter()
        .copied()
        .find(|b| *b >= need)
        .unwrap_or(COVER_BUCKETS[COVER_BUCKETS.len() - 1])
}

/// Rewrite a cover url to the `bucket` pixel size. Urls that carry no size
/// hint come back unchanged.
pub fn sized_url(url: &str, bucket: u32) -> Cow<'_, str> {
    // lh3.googleusercontent.com/<path>=w544-h544-l90-rj (also =w60-h60, =s0)
    if let Some(eq) = url.rfind("=w") {
        let tail = &url[eq + 2..];
        if let Some(h) = tail.find("-h") {
            let after = &tail[h + 2..];
            let digits = after.bytes().take_while(u8::is_ascii_digit).count();
            if digits > 0 {
                let end = eq + 2 + h + 2 + digits;
                let mut out = String::with_capacity(url.len() + 6);
                out.push_str(&url[..eq]);
                let _ = write!(out, "=w{bucket}-h{bucket}");
                out.push_str(&url[end..]);
                return Cow::Owned(out);
            }
        }
    }
    if let Some(eq) = url.rfind("=s") {
        let digits = url[eq + 2..].bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0 && eq + 2 + digits == url.len() {
            let mut out = String::with_capacity(url.len() + 6);
            out.push_str(&url[..eq]);
            let _ = write!(out, "=s{bucket}");
            return Cow::Owned(out);
        }
    }
    // i.ytimg.com/vi/<id>/<quality>.jpg[?...]
    const VI: &str = "ytimg.com/vi/";
    if let Some(vi) = url.find(VI) {
        let start = vi + VI.len();
        if let Some(slash) = url[start..].find('/') {
            let q_start = start + slash + 1;
            let q_end = url[q_start..]
                .find(['.', '?'])
                .map_or(url.len(), |e| q_start + e);
            let quality = match bucket {
                0..=320 => "mqdefault",
                321..=480 => "hqdefault",
                _ => "maxresdefault",
            };
            let mut out = String::with_capacity(url.len());
            out.push_str(&url[..q_start]);
            out.push_str(quality);
            out.push_str(&url[q_end..]);
            return Cow::Owned(out);
        }
    }
    Cow::Borrowed(url)
}

/// A song or a music video.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Track {
    /// YouTube video id.
    pub id: String,
    pub title: String,
    pub artists: Vec<Artist>,
    pub album: Option<Album>,
    pub duration: Option<Duration>,
    pub cover: Option<Cover>,
    pub explicit: bool,
    pub kind: TrackKind,
    /// Position on its album, for numbered track lists.
    pub number: Option<u32>,
    /// Saved on disk by the downloads feature.
    pub downloaded: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackKind {
    /// Streams as audio.
    #[default]
    Song,
    /// A music video card. Video audio is not wired up yet, so these are shown
    /// but cannot be played.
    Video,
}

impl Track {
    pub fn song(
        id: impl Into<String>,
        title: impl Into<String>,
        artist: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            artists: vec![Artist {
                id: None,
                name: artist.into(),
            }],
            album: None,
            duration: None,
            cover: None,
            explicit: false,
            kind: TrackKind::Song,
            number: None,
            downloaded: false,
        }
    }

    /// "A, B" from the artist credits.
    pub fn artist_names(&self) -> String {
        join_names(self.artists.iter().map(|a| a.name.as_str()))
    }

    pub fn is_current(&self, current: Option<&Track>) -> bool {
        current.is_some_and(|c| c.id == self.id)
    }
}

/// Join with ", " without building an intermediate collection per call site.
pub fn join_names<'a>(names: impl Iterator<Item = &'a str>) -> String {
    let mut out = String::new();
    for (i, n) in names.enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        out.push_str(n);
    }
    out
}

/// What a card opens as. The id is the browse id for albums and artists, the
/// playlist id for playlists, and the mix playlist id for mixes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardKind {
    #[default]
    Album,
    Single,
    Ep,
    Artist,
    /// A user or YTM playlist (VL... / PL...).
    Playlist,
    /// An endless radio: a mix (RD...) or a station.
    Mix,
    /// A mood or genre tile that opens a filtered page.
    Mood,
}

impl CardKind {
    /// Pressing the cover plays it; pressing the text opens it.
    pub fn cover_plays(self) -> bool {
        matches!(self, CardKind::Playlist | CardKind::Mix)
    }

    pub fn is_collection(self) -> bool {
        matches!(self, CardKind::Album | CardKind::Single | CardKind::Ep)
    }
}

/// Anything that is not a single track: album, artist, playlist, mix, mood.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Card {
    pub id: String,
    pub kind: CardKind,
    pub title: String,
    /// Second line: owner, artists, "N songs". Never a play count.
    pub subtitle: String,
    pub cover: Option<Cover>,
    pub explicit: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum MediaItem {
    Track(Track),
    Card(Card),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShelfKind {
    #[default]
    Grid,
    /// Three or four columns of song rows, four rows high.
    SongList,
    /// One row of 16:9 cards.
    VideoCards,
    /// Mood chips.
    Chips,
    /// Explore quick tiles with icons.
    Tiles,
}

/// One row of the home or explore feed, in the order YouTube sent it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Shelf {
    pub title: String,
    /// Small line above the title (owner name, era label).
    pub eyebrow: String,
    pub kind: ShelfKind,
    pub items: Vec<MediaItem>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CollectionKind {
    #[default]
    Playlist,
    Album,
    Single,
    Ep,
    Liked,
}

impl CollectionKind {
    /// The eyebrow over the title.
    pub fn label(self) -> &'static str {
        match self {
            CollectionKind::Playlist | CollectionKind::Liked => "Playlist",
            CollectionKind::Album => "Album",
            CollectionKind::Single => "Single",
            CollectionKind::Ep => "EP",
        }
    }
}

/// An open playlist, album or the liked-songs list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Collection {
    pub id: String,
    pub kind: CollectionKind,
    pub title: String,
    /// Playlist owner or album artist.
    pub owner: Option<Artist>,
    pub cover: Option<Cover>,
    /// Count as YouTube reported it (a long playlist loads in pages).
    pub track_count: Option<u32>,
    pub total_duration: Option<Duration>,
    pub tracks: Vec<Track>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ArtistPage {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub subscribers: Option<String>,
    pub banner: Option<Cover>,
    pub top_tracks: Vec<Track>,
    /// Albums, singles, videos, related artists... titled as YouTube did.
    pub shelves: Vec<(String, Vec<Card>)>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Suggestion {
    pub text: String,
    /// Pressing Enter plays this song outright.
    pub video_id: Option<String>,
    /// Pressing Enter opens this search instead.
    pub query: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SearchResult {
    pub query: String,
    pub top: Option<Card>,
    pub songs: Vec<Track>,
    pub videos: Vec<Track>,
    pub albums: Vec<Card>,
    pub artists: Vec<Card>,
    pub playlists: Vec<Card>,
}

/// A playlist in the account's library, for the sidebar and the library grid.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlaylistSummary {
    /// "LM" for liked songs, otherwise the bare playlist id.
    pub id: String,
    pub title: String,
    pub cover: Option<Cover>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Account {
    pub name: String,
    pub avatar: Option<Cover>,
}

/// A song saved by the downloads feature.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Download {
    pub track: Track,
    pub path: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LyricLine {
    pub start: Duration,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Lyrics {
    /// Timed lines, sorted by start time.
    Synced(Vec<LyricLine>),
    Plain(Vec<String>),
}

impl Lyrics {
    /// Index of the line playing at `position`, if any has started.
    pub fn active(&self, position: Duration) -> Option<usize> {
        match self {
            Lyrics::Synced(lines) => lines
                .iter()
                .rposition(|l| l.start <= position)
                .filter(|_| !lines.is_empty()),
            Lyrics::Plain(_) => None,
        }
    }

    pub fn len(&self) -> usize {
        match self {
            Lyrics::Synced(l) => l.len(),
            Lyrics::Plain(l) => l.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn line(&self, i: usize) -> &str {
        match self {
            Lyrics::Synced(l) => l[i].text.as_str(),
            Lyrics::Plain(l) => l[i].as_str(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LH3: &str = "https://lh3.googleusercontent.com/abc123=w544-h544-l90-rj";

    #[test]
    fn sized_urls_follow_the_bucket() {
        assert_eq!(
            sized_url(LH3, 60),
            "https://lh3.googleusercontent.com/abc123=w60-h60-l90-rj"
        );
        assert_eq!(
            sized_url("https://lh3.googleusercontent.com/x=w60-h60", 240),
            "https://lh3.googleusercontent.com/x=w240-h240"
        );
        assert_eq!(
            sized_url("https://lh3.googleusercontent.com/x=s0", 120),
            "https://lh3.googleusercontent.com/x=s120"
        );
    }

    #[test]
    fn video_thumbs_switch_quality_names() {
        assert_eq!(
            sized_url(
                "https://i.ytimg.com/vi/un6MNozSrwQ/hqdefault.jpg?sqp=x",
                180
            ),
            "https://i.ytimg.com/vi/un6MNozSrwQ/mqdefault.jpg?sqp=x"
        );
        assert_eq!(
            sized_url("https://i.ytimg.com/vi/un6MNozSrwQ/hqdefault.jpg", 544),
            "https://i.ytimg.com/vi/un6MNozSrwQ/maxresdefault.jpg"
        );
    }

    #[test]
    fn urls_without_a_size_hint_are_untouched() {
        let pl = "https://i.ytimg.com/pl_c/abc/def=CKzzpdkG-oaym";
        assert_eq!(sized_url(pl, 120), pl);
        assert_eq!(sized_url("", 120), "");
    }

    #[test]
    fn buckets_round_up_and_clamp() {
        assert_eq!(bucket_for(0.0), 60);
        assert_eq!(bucket_for(40.0), 60);
        assert_eq!(bucket_for(61.0), 120);
        assert_eq!(bucket_for(4000.0), 1200);
    }

    #[test]
    fn cover_url_for_picks_the_smallest_useful_size() {
        let c = Cover::square(LH3);
        assert_eq!(
            c.url_for(38.0),
            "https://lh3.googleusercontent.com/abc123=w60-h60-l90-rj"
        );
        assert_eq!(
            c.url_for(180.0),
            "https://lh3.googleusercontent.com/abc123=w180-h180-l90-rj"
        );
    }

    #[test]
    fn active_line_is_the_last_one_that_started() {
        let l = Lyrics::Synced(vec![
            LyricLine {
                start: Duration::from_secs(2),
                text: "a".into(),
            },
            LyricLine {
                start: Duration::from_secs(5),
                text: "b".into(),
            },
        ]);
        assert_eq!(l.active(Duration::from_secs(1)), None);
        assert_eq!(l.active(Duration::from_secs(2)), Some(0));
        assert_eq!(l.active(Duration::from_secs(9)), Some(1));
        assert_eq!(Lyrics::Plain(vec!["x".into()]).active(Duration::ZERO), None);
    }

    #[test]
    fn artist_names_join_with_commas() {
        let mut t = Track::song("v", "Title", "A");
        t.artists.push(Artist {
            id: None,
            name: "B".into(),
        });
        assert_eq!(t.artist_names(), "A, B");
        assert_eq!(join_names(std::iter::empty()), "");
    }
}
