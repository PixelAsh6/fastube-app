//! Search and search suggestions over the WEB_REMIX endpoints, parsed from
//! the generic music shelf renderers.

use serde_json::Value;

use crate::error::{Error, Result};
use crate::web::WebClient;

/// One card from a search shelf (song, video, album, artist or playlist).
#[derive(Clone, Debug, Default)]
pub struct SearchCard {
    pub title: String,
    pub subtitle: String,
    pub video_id: Option<String>,
    pub browse_id: Option<String>,
    pub playlist_id: Option<String>,
    pub thumbnail: Option<String>,
    /// width/height of the best thumbnail; 16:9 marks video-style cards
    pub aspect: Option<f32>,
    /// "3:42" style duration when the source row carries one
    pub duration: Option<String>,
    /// The row's artist channel (UC...) when a run carries it: title/artist
    /// clicks route to the artist page.
    pub artist_id: Option<String>,
    /// The row's album (MPREb...) when a run carries it: title clicks route
    /// to the album page.
    pub album_id: Option<String>,
}

/// A bare m:ss / h:mm:ss cell is a duration column, not subtitle text.
pub fn duration_like(text: &str) -> Option<String> {
    let t = text.trim();
    let ok = !t.is_empty()
        && t.chars().all(|c| c.is_ascii_digit() || c == ':')
        && t.matches(':').count() == 1
        && t.ends_with(|c: char| c.is_ascii_digit());
    ok.then(|| t.to_string())
}

/// First artist (UC...) and album (MPREb...) browse ids found in any
/// navigation endpoint of the item, at any depth. Title and artist clicks
/// route through these when the card's own endpoint is only a watch link.
fn nav_artist_album(value: &Value) -> (Option<String>, Option<String>) {
    fn walk(v: &Value, artist: &mut Option<String>, album: &mut Option<String>, depth: u32) {
        if depth > 14 || (artist.is_some() && album.is_some()) {
            return;
        }
        if let Some(id) = v["browseEndpoint"]["browseId"].as_str() {
            if artist.is_none() && id.starts_with("UC") {
                *artist = Some(id.to_owned());
            } else if album.is_none() && id.starts_with("MPREb") {
                *album = Some(id.to_owned());
            }
        }
        if let Some(o) = v.as_object() {
            for child in o.values() {
                walk(child, artist, album, depth + 1);
            }
        } else if let Some(a) = v.as_array() {
            for child in a {
                walk(child, artist, album, depth + 1);
            }
        }
    }
    let mut artist = None;
    let mut album = None;
    walk(value, &mut artist, &mut album, 0);
    (artist, album)
}

/// Everything a plain search returned, grouped by the shelf titles YouTube
/// Music sends (localized names are matched loosely: "Songs", "Videos",
/// "Albums", "Artists", "Playlists", plus the top-result card shelf).
#[derive(Clone, Debug, Default)]
pub struct SearchResult {
    pub top: Option<SearchCard>,
    pub songs: Vec<SearchCard>,
    pub videos: Vec<SearchCard>,
    pub albums: Vec<SearchCard>,
    pub artists: Vec<SearchCard>,
    pub playlists: Vec<SearchCard>,
}

fn runs_text(column: &Value) -> String {
    column["musicResponsiveListItemFlexColumnRenderer"]["text"]["runs"]
        .as_array()
        .map(|runs| {
            runs.iter()
                .filter_map(|r| r["text"].as_str())
                .collect::<String>()
        })
        .unwrap_or_default()
}

/// The individual run texts of one flex column ("Playlist", " • ",
/// "Myles Hamlyn", ...). Subtitle stats ("194K views") live on their own
/// runs, so filtering must happen per run, not per joined column.
fn run_texts(column: &Value) -> Vec<String> {
    column["musicResponsiveListItemFlexColumnRenderer"]["text"]["runs"]
        .as_array()
        .map(|runs| {
            runs.iter()
                .filter_map(|r| r["text"].as_str())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// Rebuild flowing subtitle text from a column's runs: drop the
/// "N plays/views" stat runs, then split on the bullet separators and
/// rejoin trimmed parts with " · " so every downstream split works.
fn clean_runs(runs: Vec<String>) -> String {
    let joined: String = runs
        .into_iter()
        .filter(|seg| {
            let low = seg.trim().to_lowercase();
            !(low.ends_with("plays") || low.ends_with("views"))
        })
        .collect::<String>();
    joined
        .split(['•', '·'])
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Drop a leading kind word ("Song · Kanye West" -> "Kanye West"): display
/// and lyrics artist extraction want only the real metadata, while
/// classification needs the kind prefix while it is still there.
fn strip_kind(subtitle: &str) -> String {
    let mut segs = subtitle.splitn(2, " · ");
    let first = segs.next().unwrap_or_default().trim().to_ascii_lowercase();
    let rest = segs.next().unwrap_or_default().trim().to_string();
    let is_kind = matches!(
        first.as_str(),
        "song"
            | "track"
            | "video"
            | "album"
            | "single"
            | "ep"
            | "artist"
            | "profile"
            | "playlist"
            | "radio"
    );
    if is_kind && !rest.is_empty() {
        rest
    } else {
        subtitle.to_string()
    }
}

fn card_id(item: &Value) -> (Option<String>, Option<String>, Option<String>) {
    let endpoint = &item["flexColumns"][0]["musicResponsiveListItemFlexColumnRenderer"]["text"]["runs"]
        [0]["navigationEndpoint"];
    // song shelves answer with watchEndpoint; some library layouts only
    // carry the id on playlistItemData
    let video_id = endpoint["watchEndpoint"]["videoId"]
        .as_str()
        .or(item["playlistItemData"]["videoId"].as_str())
        .map(str::to_owned);
    let browse_id = endpoint["browseEndpoint"]["browseId"]
        .as_str()
        .map(str::to_owned);
    let playlist_id = endpoint["watchPlaylistEndpoint"]["playlistId"]
        .as_str()
        .map(str::to_owned);
    (video_id, browse_id, playlist_id)
}

/// Best (largest) thumbnail url plus its aspect ratio, from every known
/// thumbnail nesting shape.
fn best_thumbnail(item: &Value) -> (Option<String>, Option<f32>) {
    crate::parsers::parse_thumbnails(item)
        .last()
        .map(|t| {
            let aspect = match (t.width, t.height) {
                (Some(w), Some(h)) if h > 0 => Some(w as f32 / h as f32),
                _ => None,
            };
            (Some(t.url.clone()), aspect)
        })
        .unwrap_or((None, None))
}

/// Build a card from whichever renderer shape is present: a responsive list
/// item (search/list pages), a two-row item (carousel shelves), or a card
/// shelf header.
pub fn card_from_any(renderer: &Value) -> Option<SearchCard> {
    if renderer["flexColumns"].is_array() {
        return card_from_item(renderer);
    }
    if renderer["title"].is_object() {
        // two-row items keep their navigation at the item level, card shelf
        // titles keep it inside the title run
        let endpoint = if renderer["navigationEndpoint"].is_object() {
            &renderer["navigationEndpoint"]
        } else {
            &renderer["title"]["runs"][0]["navigationEndpoint"]
        };
        let title = renderer["title"]["runs"]
            .as_array()
            .map(|runs| {
                runs.iter()
                    .filter_map(|r| r["text"].as_str())
                    .collect::<String>()
            })
            .unwrap_or_default();
        if title.is_empty() {
            return None;
        }
        let subtitle = renderer["subtitle"]["runs"]
            .as_array()
            .map(|runs| {
                clean_runs(
                    runs.iter()
                        .filter_map(|r| r["text"].as_str().map(str::to_owned))
                        .collect(),
                )
            })
            .unwrap_or_default();
        let playlist_id = endpoint["watchPlaylistEndpoint"]["playlistId"]
            .as_str()
            .map(str::to_owned);
        let browse_id = endpoint["browseEndpoint"]["browseId"]
            .as_str()
            .map(str::to_owned);
        let video_id = endpoint["watchEndpoint"]["videoId"]
            .as_str()
            .map(str::to_owned);
        let (thumbnail, aspect) = best_thumbnail(renderer);
        let (artist_id, album_id) = nav_artist_album(renderer);
        return Some(SearchCard {
            title,
            subtitle,
            video_id,
            browse_id,
            playlist_id,
            thumbnail,
            aspect,
            duration: None,
            artist_id,
            album_id,
        });
    }
    None
}

fn card_from_item(item: &Value) -> Option<SearchCard> {
    let columns = item["flexColumns"].as_array()?;
    if columns.is_empty() {
        return None;
    }
    let title = runs_text(&columns[0]);
    if title.is_empty() {
        return None;
    }
    let mut duration = None;
    let mut parts: Vec<String> = Vec::new();
    for c in columns.iter().skip(1) {
        let runs = run_texts(c);
        if runs.is_empty() {
            continue;
        }
        // a bare m:ss cell is the duration column
        if let Some(d) = duration_like(&runs.concat()) {
            duration = Some(d);
            continue;
        }
        let s = clean_runs(runs);
        if !s.is_empty() {
            parts.push(s);
        }
    }
    let subtitle = parts.join(" · ");
    let (video_id, browse_id, playlist_id) = card_id(item);
    let (thumbnail, aspect) = best_thumbnail(item);
    let (artist_id, album_id) = nav_artist_album(item);
    Some(SearchCard {
        title,
        subtitle,
        video_id,
        browse_id,
        playlist_id,
        thumbnail,
        aspect,
        duration,
        artist_id,
        album_id,
    })
}

fn card_from_top(item: &Value) -> Option<SearchCard> {
    // musicCardShelfRenderer keeps title and subtitle one level deeper.
    let title = item["title"]["runs"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    if title.is_empty() {
        return None;
    }
    let subtitle = item["subtitle"]["runs"]
        .as_array()
        .map(|runs| {
            runs.iter()
                .filter_map(|r| r["text"].as_str())
                .collect::<String>()
        })
        .unwrap_or_default();
    let endpoint = &item["title"]["runs"][0]["navigationEndpoint"];
    let video_id = endpoint["watchEndpoint"]["videoId"]
        .as_str()
        .map(str::to_owned);
    let browse_id = endpoint["browseEndpoint"]["browseId"]
        .as_str()
        .map(str::to_owned);
    let playlist_id = endpoint["watchPlaylistEndpoint"]["playlistId"]
        .as_str()
        .map(str::to_owned);
    let (thumbnail, aspect) = best_thumbnail(item);
    let (artist_id, album_id) = nav_artist_album(item);
    Some(SearchCard {
        title,
        subtitle,
        video_id,
        browse_id,
        playlist_id,
        thumbnail,
        aspect,
        duration: None,
        artist_id,
        album_id,
    })
}

/// Which result group a card belongs to, judged by the subtitle prefix
/// ("Song · artist", "Album · ...", "Playlist · ..."; the legacy " • "
/// separator still matches). The current search layout puts
/// untitled groups and loose itemSections in the response, so shelf titles
/// cannot be trusted; the card's own subtitle is stable.
fn classify(subtitle: &str) -> Option<&'static str> {
    let kind = subtitle
        .split(['•', '·'])
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    match kind.as_str() {
        "song" | "track" => Some("songs"),
        "video" => Some("videos"),
        "album" | "single" | "ep" => Some("albums"),
        "artist" | "profile" => Some("artists"),
        "playlist" | "radio" => Some("playlists"),
        _ => None,
    }
}

fn push_card(card: SearchCard, out: &mut SearchResult) {
    match classify(&card.subtitle) {
        Some(group) => {
            let mut card = card;
            card.subtitle = strip_kind(&card.subtitle);
            match group {
                "songs" => out.songs.push(card),
                "videos" => out.videos.push(card),
                "albums" => out.albums.push(card),
                "artists" => out.artists.push(card),
                _ => out.playlists.push(card),
            }
        }
        _ => {
            if out.top.is_none() && !card.title.is_empty() {
                // unclassifiable first cards become the top result
                out.top = Some(card);
            }
        }
    }
}

/// Parse a search response body into grouped results.
pub fn parse_search(body: &Value) -> SearchResult {
    let mut out = SearchResult::default();
    let sections = body["contents"]["tabbedSearchResultsRenderer"]["tabs"][0]["tabRenderer"]
        ["content"]["sectionListRenderer"]["contents"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    for section in sections {
        if let Some(card) = card_from_top(&section["musicCardShelfRenderer"]) {
            out.top = Some(card);
            continue;
        }
        for item in section["musicShelfRenderer"]["contents"]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            if let Some(card) = card_from_item(&item) {
                push_card(card, &mut out);
            }
        }
        for inner in section["itemSectionRenderer"]["contents"]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            // itemSections wrap the renderer one level deeper
            let renderer = if inner["musicResponsiveListItemRenderer"].is_object() {
                &inner["musicResponsiveListItemRenderer"]
            } else {
                &inner
            };
            if let Some(card) = card_from_item(renderer) {
                push_card(card, &mut out);
            }
        }
    }
    out
}

pub async fn search(client: &WebClient, query: &str) -> Result<SearchResult> {
    if query.trim().is_empty() {
        return Err(Error::InvalidInput("empty search query".into()));
    }
    let body = serde_json::json!({ "query": query });
    let response = client.post("search", body).await?;
    Ok(parse_search(&response))
}

/// One autocomplete suggestion; `video_id` is set when the suggestion is
/// directly playable, `query` when it redirects to a search page.
#[derive(Clone, Debug, Default)]
pub struct Suggestion {
    pub text: String,
    pub video_id: Option<String>,
    pub query: Option<String>,
}

pub fn parse_suggestions(body: &Value) -> Vec<Suggestion> {
    let mut out = Vec::new();
    for section in body["contents"].as_array().cloned().unwrap_or_default() {
        for item in section["searchSuggestionsSectionRenderer"]["contents"]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            let s = &item["searchSuggestionRenderer"];
            let text = s["suggestion"]["runs"]
                .as_array()
                .map(|runs| {
                    runs.iter()
                        .filter_map(|r| r["text"].as_str())
                        .collect::<String>()
                })
                .unwrap_or_default();
            if text.is_empty() {
                continue;
            }
            let video_id = s["navigationEndpoint"]["watchEndpoint"]["videoId"]
                .as_str()
                .map(str::to_owned);
            let query = s["navigationEndpoint"]["searchEndpoint"]["query"]
                .as_str()
                .map(str::to_owned);
            out.push(Suggestion {
                text,
                video_id,
                query,
            });
        }
    }
    out
}

pub async fn suggestions(client: &WebClient, input: &str) -> Result<Vec<Suggestion>> {
    let body = serde_json::json!({ "input": input });
    let response = client.post("music/get_search_suggestions", body).await?;
    Ok(parse_suggestions(&response))
}
