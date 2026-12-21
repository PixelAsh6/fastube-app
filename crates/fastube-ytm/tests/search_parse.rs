//! Offline parse tests against recorded fixtures.

use fastube_ytm::{parse_search, parse_suggestions};

const SEARCH: &str = include_str!("fixtures/search_streetlights.json");
const SUGGESTIONS: &str = include_str!("fixtures/suggestions_streetlights.json");

#[test]
fn search_fixture_parses_into_groups() {
    let body: serde_json::Value = serde_json::from_str(SEARCH).unwrap();
    let out = parse_search(&body);
    // the recorded layout: loose itemSection cards classified by subtitle
    assert_eq!(out.songs.len(), 7, "songs");
    assert_eq!(out.playlists.len(), 6, "playlists");
    assert_eq!(out.videos.len(), 3, "videos");
    assert_eq!(out.albums.len(), 3, "albums (singles count here)");
    assert_eq!(out.artists.len(), 4, "artists (artist + profile cards)");
    assert!(
        out.songs.iter().all(|c| c.video_id.is_some()),
        "song cards carry a videoId"
    );
}

#[test]
fn suggestions_fixture_parses() {
    let body: serde_json::Value = serde_json::from_str(SUGGESTIONS).unwrap();
    let out = parse_suggestions(&body);
    assert!(out.len() >= 3, "suggestions parsed: {}", out.len());
    assert!(out[0].text.to_lowercase().contains("street"));
    assert!(out.iter().any(|s| s.query.is_some()));
}
