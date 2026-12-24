//! # fastube-ytm
//!
//! FasTUBE's client for YouTube Music's internal API (YouTubei). The
//! sign-in, library, playlist and rating workflows are vendored from
//! [ytmusicapi-rs](https://github.com/11philip22/ytmusicapi-rs) (MIT, see
//! THIRD-PARTY-NOTICES.md at the repository root) and maintained here.
//! Search, browse, history and stream resolution are FasTUBE additions.
//!
//! ## What it covers
//!
//! - Library playlists, playlist contents and edits: [`YTMusicClient`]
//! - Liked songs and rating: [`YTMusicClient::get_liked_songs`], [`YTMusicClient::rate_song`]
//! - Song metadata without sign-in: [`YTMusicClient::get_song`]
//! - Stream resolution for playback and downloads (VISIONOS player client, HLS fallback)
//!
//! ## Authentication
//!
//! Authenticated requests use browser cookies captured at sign-in. The cookie
//! string must include `__Secure-3PAPISID` (it keys the `SAPISIDHASH`
//! authorization header). In the app the WebView2 sign-in helper stores it; in
//! tests it comes from a scrubbed `headers.json`.
//!
//! ## Error behaviour
//!
//! All fallible APIs return [`Result`], backed by [`Error`]: auth-required
//! methods fail with [`Error::AuthRequired`] without cookies, network failures
//! as [`Error::Http`], non-2xx or API error payloads as [`Error::Server`],
//! decode failures as [`Error::Json`], bad input as [`Error::InvalidInput`],
//! unreadable credentials as [`Error::InvalidAuth`]. The client sets its own
//! request timeouts; it does not retry or poll. The API is unofficial and can
//! change without notice.
macro_rules! path {
    ($($segment:expr),* $(,)?) => {
        [$($crate::nav::PathSegment::from($segment)),*]
    };
}

mod artist;
mod auth;
mod browse;
mod client;
mod context;
mod error;
mod lyrics;
mod nav;
mod parsers;
mod search;
mod streams;
mod types;
mod web;

pub use lyrics::Lyrics;
pub use lyrics::fetch as fetch_lyrics;

pub use artist::{ArtistPage, artist, parse_artist};
pub use auth::BrowserAuth;
pub use browse::{
    AccountInfo, AlbumPage, QueueItem, Shelf, ShelfKind, account_info, album, explore, history,
    home, next, parse_album, playlist,
};
pub use client::{YTMusicClient, YTMusicClientBuilder};
pub use error::{Error, Result};
pub use search::{
    SearchCard, SearchResult, Suggestion, card_from_any, parse_search, parse_suggestions, search,
    suggestions,
};
pub use streams::{Stream, Want, audio_formats, audio_stream, pick_audio, player, stream_bytes};
pub use types::*;
pub use web::WebClient;
