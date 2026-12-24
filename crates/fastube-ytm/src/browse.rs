//! Browse pages: home feed, album, artist, public playlist, and the next/radio
//! queue. Parsed from carousel shelves and list item renderers.

use serde_json::{Value, json};

use crate::error::{Error, Result};
use crate::search::{SearchCard, card_from_any};
use crate::web::WebClient;

/// One card on a shelf or list page.
pub type Card = SearchCard;

/// A titled group of cards (a row on the home feed, an album's track list).
#[derive(Clone, Debug, Default)]
pub struct Shelf {
    pub title: String,
    /// small caps line above the title (owner name, STATION, era labels)
    pub eyebrow: String,
    /// which visual pattern YouTube renders this shelf with
    pub kind: ShelfKind,
    pub items: Vec<Card>,
    /// navigation id for "more from this shelf" when present
    pub browse_id: Option<String>,
    pub playlist_id: Option<String>,
}

/// How a shelf renders, decided from the item renderers and thumbnail
/// aspect YouTube sent. Kept data-driven so home/explore/history follow
/// whatever layout YouTube serves without app-side reordering.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShelfKind {
    /// square two-row cards (albums, playlists, mixes)
    #[default]
    Grid,
    /// responsive list rows (songs, trending)
    SongList,
    /// 16:9 two-row cards (music videos, stations)
    VideoCards,
    /// mood / navigation buttons
    Chips,
    /// explore quick tiles (New releases / Charts / Moods & genres)
    Tiles,
}

fn shelf_from_carousel(section: &Value) -> Option<Shelf> {
    let c = section.get("musicCarouselShelfRenderer")?;
    let header = &c["header"];
    let hr = [
        "musicCarouselShelfBasicHeaderRenderer",
        "musicCarouselShelfRendererHeaderRenderer",
        "musicResponsiveHeaderRenderer",
    ]
    .iter()
    .find_map(|k| header.get(k))
    .unwrap_or(&Value::Null);
    let title = hr["title"]["runs"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let eyebrow = hr["subtitle"]["runs"]
        .as_array()
        .map(|runs| {
            runs.iter()
                .filter_map(|r| r["text"].as_str())
                .collect::<String>()
        })
        .unwrap_or_default();
    let mut items = Vec::new();
    let mut saw_two_row = false;
    let mut saw_list_item = false;
    let mut saw_chip = false;
    for content in c["contents"].as_array().cloned().unwrap_or_default() {
        if let Some(card) = card_from_any(&content["musicTwoRowItemRenderer"]) {
            saw_two_row = true;
            items.push(card);
        } else if let Some(card) = card_from_any(&content["musicResponsiveListItemRenderer"]) {
            saw_list_item = true;
            items.push(card);
        } else if let Some(btn) = content.get("musicNavigationButtonRenderer") {
            // radio / mood chips: a button into a playlist or a browse page
            saw_chip = true;
            let text = btn["buttonText"]["runs"][0]["text"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            if text.is_empty() {
                continue;
            }
            let endpoint = &btn["clickEndpoint"];
            items.push(Card {
                title: text,
                subtitle: String::new(),
                video_id: None,
                browse_id: endpoint["browseEndpoint"]["browseId"]
                    .as_str()
                    .map(str::to_owned),
                playlist_id: endpoint["watchPlaylistEndpoint"]["playlistId"]
                    .as_str()
                    .map(str::to_owned),
                thumbnail: None,
                aspect: None,
                duration: None,
                artist_id: None,
                album_id: None,
            });
        }
    }
    // YouTube decides the shape by item type and thumbnail aspect; mirror it
    let kind = if saw_chip && !saw_two_row && !saw_list_item {
        ShelfKind::Chips
    } else if saw_list_item {
        ShelfKind::SongList
    } else {
        match items.first().and_then(|c| c.aspect) {
            Some(a) if a > 1.5 => ShelfKind::VideoCards,
            _ => ShelfKind::Grid,
        }
    };
    let endpoint = &hr["title"]["runs"][0]["navigationEndpoint"];
    Some(Shelf {
        title,
        eyebrow,
        kind,
        items,
        browse_id: endpoint["browseEndpoint"]["browseId"]
            .as_str()
            .map(str::to_owned),
        playlist_id: endpoint["watchPlaylistEndpoint"]["playlistId"]
            .as_str()
            .map(str::to_owned),
    })
}

fn shelf_from_list(section: &Value) -> Option<Shelf> {
    let s = section.get("musicShelfRenderer")?;
    let title = s["title"]["runs"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let mut items = Vec::new();
    for content in s["contents"].as_array().cloned().unwrap_or_default() {
        if let Some(card) = card_from_any(&content["musicResponsiveListItemRenderer"]) {
            items.push(card);
        }
    }
    Some(Shelf {
        title,
        eyebrow: String::new(),
        kind: ShelfKind::SongList,
        items,
        browse_id: s["title"]["runs"][0]["navigationEndpoint"]["browseEndpoint"]["browseId"]
            .as_str()
            .map(str::to_owned),
        playlist_id: None,
    })
}

fn section_shelves(body: &Value) -> Vec<Shelf> {
    let mut out = Vec::new();
    let sections = body["contents"]["singleColumnBrowseResultsRenderer"]["tabs"][0]["tabRenderer"]
        ["content"]["sectionListRenderer"]["contents"]
        .as_array()
        .cloned()
        .or_else(|| {
            body["contents"]["sectionListRenderer"]["contents"]
                .as_array()
                .cloned()
        })
        .unwrap_or_default();
    for section in sections {
        if let Some(shelf) = shelf_from_carousel(&section) {
            out.push(shelf);
        }
        if let Some(shelf) = shelf_from_list(&section) {
            out.push(shelf);
        }
        if let Some(shelf) = shelf_from_tiles(&section) {
            out.push(shelf);
        }
    }
    out
}

/// Explore's big quick tiles (New releases / Charts / Moods & genres):
/// a musicTileShelfRenderer of navigation tiles.
fn shelf_from_tiles(section: &Value) -> Option<Shelf> {
    let t = section.get("musicTileShelfRenderer")?;
    let mut items = Vec::new();
    for content in t["tiles"].as_array().cloned().unwrap_or_default() {
        let tile = content
            .get("musicTileShelfItemRenderer")
            .or_else(|| content.get("musicNavigationButtonRenderer"))?;
        let title = tile["title"]["runs"][0]["text"]
            .as_str()
            .or_else(|| tile["buttonText"]["runs"][0]["text"].as_str())
            .unwrap_or_default();
        if title.is_empty() {
            continue;
        }
        let endpoint = &tile["navigationEndpoint"];
        items.push(Card {
            title: title.to_owned(),
            subtitle: String::new(),
            video_id: None,
            browse_id: endpoint["browseEndpoint"]["browseId"]
                .as_str()
                .map(str::to_owned),
            playlist_id: endpoint["watchPlaylistEndpoint"]["playlistId"]
                .as_str()
                .map(str::to_owned),
            thumbnail: None,
            aspect: None,
            duration: None,
            artist_id: None,
            album_id: None,
        });
    }
    if items.is_empty() {
        return None;
    }
    Some(Shelf {
        title: String::new(),
        eyebrow: String::new(),
        kind: ShelfKind::Tiles,
        items,
        browse_id: None,
        playlist_id: None,
    })
}

/// The home feed: rows of mixes, albums, artists, playlists.
pub async fn home(client: &WebClient) -> Result<Vec<Shelf>> {
    let body = client
        .post("browse", json!({ "browseId": "FEmusic_home" }))
        .await?;
    Ok(section_shelves(&body))
}

/// The explore tab: new releases, moods, charts, trending. Same shelf
/// shapes as home, so the same renderer set covers it.
pub async fn explore(client: &WebClient) -> Result<Vec<Shelf>> {
    let body = client
        .post("browse", json!({ "browseId": "FEmusic_explore" }))
        .await?;
    Ok(section_shelves(&body))
}

/// The account's listen history (requires cookies), same shelf shape as home.
pub async fn history(client: &WebClient) -> Result<Vec<Shelf>> {
    let body = client
        .post("browse", json!({ "browseId": "FEmusic_history" }))
        .await?;
    Ok(section_shelves(&body))
}

/// The signed-in account: display name and avatar url (title bar pfp).
#[derive(Clone, Debug, Default)]
pub struct AccountInfo {
    pub name: String,
    pub thumb: Option<String>,
}

/// Read the account switcher menu for the signed-in identity. Requires
/// cookies; without them the menu shape is absent and the name falls back.
pub async fn account_info(client: &WebClient) -> Result<AccountInfo> {
    // the account menu carries a "Your channel" compact link whose browseId
    // is the user's music channel; the menu itself has no photo
    let body = client.post("account/account_menu", json!({})).await?;
    let mut channel_id = None;
    let sections =
        body["actions"][0]["openPopupAction"]["popup"]["multiPageMenuRenderer"]["sections"]
            .as_array()
            .cloned()
            .unwrap_or_default();
    for section in &sections {
        for item in section["multiPageMenuSectionRenderer"]["items"]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            let link = &item["compactLinkRenderer"];
            let page_type = link["navigationEndpoint"]["browseEndpoint"]
                ["browseEndpointContextSupportedConfigs"]["browseEndpointContextMusicConfig"]
                ["pageType"]
                .as_str();
            if page_type == Some("MUSIC_PAGE_TYPE_USER_CHANNEL") {
                channel_id = link["navigationEndpoint"]["browseEndpoint"]["browseId"]
                    .as_str()
                    .map(str::to_owned);
            }
        }
    }
    let Some(browse_id) = channel_id else {
        return Ok(AccountInfo::default());
    };
    // the channel page header carries the display name and the avatar;
    // channels use musicVisualHeaderRenderer (foregroundThumbnail), plain
    // responsive headers keep the thumbnail field
    let ch = client
        .post("browse", json!({ "browseId": browse_id }))
        .await?;
    let hr = &ch["header"]["musicResponsiveHeaderRenderer"];
    let vh = &ch["header"]["musicVisualHeaderRenderer"];
    let title = |h: &Value| h["title"]["runs"][0]["text"].as_str().map(str::to_owned);
    let name = title(hr)
        .or_else(|| title(vh))
        .unwrap_or_else(|| "Account".into());
    let thumb_of = |h: &Value| {
        ["thumbnail", "foregroundThumbnail"].iter().find_map(|k| {
            h[*k]["musicThumbnailRenderer"]["thumbnail"]["thumbnails"]
                .as_array()
                .and_then(|ts| ts.iter().filter_map(|t| t["url"].as_str()).next_back())
                .map(str::to_owned)
        })
    };
    let thumb = thumb_of(hr).or_else(|| thumb_of(vh));
    Ok(AccountInfo { name, thumb })
}

/// An album page: header metadata plus the track list.
#[derive(Clone, Debug, Default)]
pub struct AlbumPage {
    pub title: String,
    pub artist: String,
    pub year: Option<String>,
    pub track_count: Option<u32>,
    pub duration: Option<String>,
    pub playlist_id: Option<String>,
    pub tracks: Vec<Card>,
    pub thumbnails: Vec<String>,
}

fn runs_joined(node: &Value) -> String {
    node["runs"]
        .as_array()
        .map(|runs| {
            runs.iter()
                .filter_map(|r| r["text"].as_str())
                .collect::<String>()
        })
        .unwrap_or_default()
}

fn album_tracks(shelf: &Value) -> Vec<Card> {
    let mut tracks = Vec::new();
    for item in shelf["contents"].as_array().cloned().unwrap_or_default() {
        let r = &item["musicResponsiveListItemRenderer"];
        if !r.is_object() {
            continue;
        }
        if let Some(mut card) = card_from_any(r) {
            // the album playlist id rides on each track's play overlay
            if card.playlist_id.is_none() {
                card.playlist_id = r["overlay"]["musicItemThumbnailOverlayRenderer"]["content"]
                    ["musicPlayButtonRenderer"]["playNavigationEndpoint"]["watchEndpoint"]
                    ["playlistId"]
                    .as_str()
                    .map(str::to_owned);
            }
            // playlist/album rows carry the duration in a fixed column; the
            // flex-column subtitle only holds artist and album
            if card.duration.is_none() {
                for col in r["fixedColumns"].as_array().cloned().unwrap_or_default() {
                    let text = &col["musicResponsiveListItemFixedColumnRenderer"]["text"];
                    let t = text["runs"][0]["text"]
                        .as_str()
                        .or_else(|| text["simpleText"].as_str());
                    if let Some(t) = t
                        && let Some(d) = crate::search::duration_like(t)
                    {
                        card.duration = Some(d);
                        break;
                    }
                }
            }
            tracks.push(card);
        }
    }
    tracks
}

/// Parse an album browse response (browseId `MPREb_...`). Albums come in a
/// two-column layout with a responsive header and the track shelf in the
/// secondary contents; the single-column shape stays supported as fallback.
pub fn parse_album(body: &Value) -> AlbumPage {
    let mut page = AlbumPage::default();
    let two_col = &body["contents"]["twoColumnBrowseResultsRenderer"];
    let tabs = &two_col["tabs"][0]["tabRenderer"]["content"]["sectionListRenderer"]["contents"];
    let single = &body["contents"]["singleColumnBrowseResultsRenderer"]["tabs"][0]["tabRenderer"]["content"]
        ["sectionListRenderer"]["contents"];
    let sections = tabs
        .as_array()
        .or(single.as_array())
        .cloned()
        .unwrap_or_default();

    let mut first = sections.first();
    let mut header = &Value::Null;
    for s in sections.iter() {
        // editable playlists (personal/mixes) nest the responsive header
        // inside musicEditablePlaylistDetailHeaderRenderer.header
        let hr = s
            .get("musicEditablePlaylistDetailHeaderRenderer")
            .and_then(|e| e.get("header"))
            .and_then(|h| h.get("musicResponsiveHeaderRenderer"))
            .or_else(|| {
                ["musicResponsiveHeaderRenderer", "musicDetailHeaderRenderer"]
                    .iter()
                    .find_map(|k| s.get(k))
            });
        if let Some(h) = hr {
            header = h;
            first = Some(s);
            break;
        }
    }
    if let Some(h) = header.as_object() {
        let h = Value::Object(h.clone());
        page.title = runs_joined(&h["title"]);
        let runs = h["subtitle"]["runs"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        // artist = the subtitle run that links to a channel; year = a bare
        // four-digit run; the leading run is the release type
        page.artist = runs
            .iter()
            .find(|r| r["navigationEndpoint"]["browseEndpoint"]["browseId"].is_string())
            .and_then(|r| r["text"].as_str())
            .unwrap_or_default()
            .to_owned();
        page.year = runs
            .iter()
            .filter_map(|r| r["text"].as_str())
            .find(|t| t.len() == 4 && t.chars().all(|c| c.is_ascii_digit()))
            .map(str::to_owned);
        let second = runs_joined(&h["secondSubtitle"]);
        let parts: Vec<&str> = second.split("•").map(str::trim).collect();
        if let Some(n) = parts.first().and_then(|p| p.split(" ").next()) {
            page.track_count = n.parse().ok();
        }
        page.duration = parts.get(1).map(|s| (*s).to_owned());
        page.thumbnails = h["thumb"]["musicThumbnailRenderer"]["thumbnail"]["thumbnails"]
            .as_array()
            .or_else(|| {
                h["thumbnail"]["musicThumbnailRenderer"]["thumbnail"]["thumbnails"].as_array()
            })
            .map(|t| {
                t.iter()
                    .filter_map(|t| t["url"].as_str())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
    }
    // artist fallback: microformat description "Type • Artist"
    if page.artist.is_empty() {
        let desc = body["microformat"]["microformatDataRenderer"]["description"]
            .as_str()
            .unwrap_or_default();
        if let Some(last) = desc.split("•").map(str::trim).last() {
            page.artist = last.to_owned();
        }
    }

    // tracks: the shelf inside the primary column, else the secondary column.
    // playlists carry the header and the shelf in different sections, so
    // scan every section before falling back
    let mut shelf = Value::Null;
    if let Some(s) = first.and_then(|s| s.get("musicPlaylistShelfRenderer")) {
        shelf = s.clone();
    }
    if !shelf["contents"].is_array()
        && let Some(s) = sections
            .iter()
            .find_map(|s| s.get("musicPlaylistShelfRenderer"))
    {
        shelf = s.clone();
    }
    if !shelf["contents"].is_array()
        && let Some(s2) = two_col["secondaryContents"]["sectionListRenderer"]["contents"]
            .as_array()
            .and_then(|a| a.first())
        && let Some(s) = s2
            .get("musicShelfRenderer")
            .or_else(|| s2.get("musicPlaylistShelfRenderer"))
    {
        shelf = s.clone();
    }
    if !shelf["contents"].is_array()
        && let Some(s) = first.and_then(|s| s.get("musicShelfRenderer"))
    {
        shelf = s.clone();
    }
    page.tracks = album_tracks(&shelf);
    page.playlist_id = page
        .tracks
        .iter()
        .find_map(|t| t.playlist_id.clone())
        .or_else(|| shelf["playlistId"].as_str().map(str::to_owned));
    if page.track_count.is_none() {
        page.track_count = Some(page.tracks.len() as u32);
    }
    page
}

pub async fn album(client: &WebClient, browse_id: &str) -> Result<AlbumPage> {
    let body = client
        .post("browse", json!({ "browseId": browse_id }))
        .await?;
    let page = parse_album(&body);
    if page.title.is_empty() {
        return Err(Error::Protocol(format!(
            "album browse returned no header for {browse_id}"
        )));
    }
    Ok(page)
}

/// A public playlist page (browseId `VL...` or bare `PL...`).
pub async fn playlist(client: &WebClient, id: &str) -> Result<Vec<Shelf>> {
    let browse_id = if id.starts_with("VL") {
        id.to_string()
    } else {
        format!("VL{id}")
    };
    let body = client
        .post("browse", json!({ "browseId": browse_id }))
        .await?;
    Ok(section_shelves(&body))
}

/// One row of the radio / autoplay queue from the `next` endpoint.
#[derive(Clone, Debug, Default)]
pub struct QueueItem {
    pub title: String,
    pub author: String,
    pub video_id: Option<String>,
    pub playlist_id: Option<String>,
    pub duration: Option<String>,
    pub thumbnail: Option<String>,
    pub selected: bool,
}

fn queue_items(body: &Value) -> Vec<QueueItem> {
    let panels = body["contents"]["singleColumnMusicWatchNextResultsRenderer"]["tabbedRenderer"]
        ["watchNextTabbedResultsRenderer"]["tabs"][0]["tabRenderer"]["content"]
        ["musicQueueRenderer"]["content"]["playlistPanelRenderer"]["contents"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let mut out = Vec::new();
    for item in panels {
        let r = &item["playlistPanelVideoRenderer"];
        if !r.is_object() {
            continue;
        }
        let title = r["title"]["runs"]
            .as_array()
            .map(|runs| {
                runs.iter()
                    .filter_map(|r| r["text"].as_str())
                    .collect::<String>()
            })
            .unwrap_or_default();
        if title.is_empty() {
            continue;
        }
        out.push(QueueItem {
            title,
            author: r["longBylineText"]["runs"][0]["text"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            video_id: r["videoId"].as_str().map(str::to_owned),
            playlist_id: r["playlistId"].as_str().map(str::to_owned),
            duration: r["lengthText"]["runs"][0]["text"]
                .as_str()
                .map(str::to_owned),
            thumbnail: r["thumbnail"]["thumbnails"]
                .as_array()
                .and_then(|t| t.last())
                .and_then(|t| t["url"].as_str())
                .map(str::to_owned),
            selected: r["selected"].as_bool().unwrap_or(false),
        });
    }
    out
}

/// The watch-next queue for a video (with `radio_id` for autoplay radio).
pub async fn next(
    client: &WebClient,
    video_id: &str,
    radio_id: Option<&str>,
) -> Result<Vec<QueueItem>> {
    let mut body = json!({ "videoId": video_id });
    if let Some(r) = radio_id {
        body["playlistId"] = json!(r);
    }
    let resp = client.post("next", body).await?;
    let items = queue_items(&resp);
    if items.is_empty() {
        return Err(Error::Protocol(format!("empty queue for {video_id}")));
    }
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Personal playlists and mixes answer with an editable header that
    /// nests the responsive header, and keep the track shelf in the
    /// secondary contents.
    #[test]
    fn parses_editable_playlist_header_and_shelf() {
        let body = json!({
            "contents": { "twoColumnBrowseResultsRenderer": {
                "tabs": [{ "tabRenderer": { "content": { "sectionListRenderer": { "contents": [{
                    "musicEditablePlaylistDetailHeaderRenderer": {
                        "header": { "musicResponsiveHeaderRenderer": {
                            "title": { "runs": [{ "text": "Replay Mix" }] },
                            "subtitle": { "runs": [
                                { "text": "Playlist" },
                                { "text": " • Private • " },
                                { "text": "2026" }
                            ] },
                            "secondSubtitle": { "runs": [{ "text": "287 tracks" }] }
                        } }
                    }
                }] } } } }],
                "secondaryContents": { "sectionListRenderer": { "contents": [{
                    "musicPlaylistShelfRenderer": {
                        "playlistId": "PLtest",
                        "contents": [
                            { "musicResponsiveListItemRenderer": {
                                "flexColumns": [
                                    { "musicResponsiveListItemFlexColumnRenderer": {
                                        "text": { "runs": [{ "text": "VALIDARE",
                                            "navigationEndpoint": { "watchEndpoint": { "videoId": "Qdz29HUBQm4" } } }] } } },
                                    { "musicResponsiveListItemFlexColumnRenderer": {
                                        "text": { "runs": [{ "text": "Oscar IDK" }] } } }
                                ],
                                "overlay": { "musicItemThumbnailOverlayRenderer": { "content": {
                                    "musicPlayButtonRenderer": { "playNavigationEndpoint": {
                                        "watchEndpoint": { "playlistId": "PLtest" } } } } } }
                            } }
                        ]
                    }
                }] } }
            } }
        });
        let page = parse_album(&body);
        assert_eq!(page.title, "Replay Mix");
        assert_eq!(page.year.as_deref(), Some("2026"));
        assert_eq!(page.track_count, Some(287));
        assert_eq!(page.tracks.len(), 1);
        assert_eq!(page.tracks[0].video_id.as_deref(), Some("Qdz29HUBQm4"));
        assert_eq!(page.playlist_id.as_deref(), Some("PLtest"));
    }
}
