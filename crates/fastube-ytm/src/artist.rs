//! Artist page: header, top tracks and the album/single/video shelves.

use serde_json::{Value, json};

use crate::error::Result;
use crate::search::{SearchCard, card_from_any};
use crate::web::WebClient;

#[derive(Clone, Debug, Default)]
pub struct ArtistPage {
    pub name: String,
    pub description: Option<String>,
    pub subscriber_count: Option<String>,
    /// Songs shelf: playable with a video_id.
    pub top_tracks: Vec<SearchCard>,
    /// Cards whose subtitle classifies them as albums / singles / videos.
    pub albums: Vec<SearchCard>,
    pub singles: Vec<SearchCard>,
    pub videos: Vec<SearchCard>,
    /// Every other shelf, kept by its own title (playlists, fans might like...).
    pub shelves: Vec<(String, Vec<SearchCard>)>,
}

pub async fn artist(client: &WebClient, browse_id: &str) -> Result<ArtistPage> {
    let body = client
        .post("browse", json!({ "browseId": browse_id }))
        .await?;
    Ok(parse_artist(&body))
}

/// Sections live under the single-column tab; some layouts answer with a
/// plain contents list, so try both.
fn sections(body: &Value) -> Vec<&Value> {
    let tab = &body["contents"]["singleColumnBrowseResultsRenderer"]["tabs"];
    if tab.is_array() {
        let content = &tab[0]["tabRenderer"]["content"]["sectionListRenderer"]["contents"];
        if content.is_array() {
            return content.as_array().unwrap().iter().collect();
        }
    }
    if body["contents"].is_array() {
        return body["contents"].as_array().unwrap().iter().collect();
    }
    Vec::new()
}

fn runs_text(node: &Value) -> Option<String> {
    node["runs"]
        .as_array()
        .and_then(|runs| runs.first())
        .and_then(|r| r["text"].as_str())
        .map(String::from)
}

fn header(body: &Value) -> (String, Option<String>, Option<String>) {
    let mut name = String::new();
    let mut description = None;
    let mut subscribers = None;
    for section in sections(body) {
        for key in [
            "musicImmersiveHeaderRenderer",
            "musicResponsiveHeaderRenderer",
        ] {
            let h = &section[key];
            if h.is_null() {
                continue;
            }
            if name.is_empty()
                && let Some(t) = runs_text(&h["title"])
            {
                name = t;
            }
            if description.is_none() {
                description = runs_text(&h["description"]);
            }
            // subscriber count rides on different fields per layout
            if subscribers.is_none() {
                subscribers = h["subscriptionButton"]["subscriberCountText"]
                    .as_str()
                    .map(String::from)
                    .or_else(|| runs_text(&h["subscriptionButton"]["subscriberCountText"]))
                    .or_else(|| {
                        h["subscriptionButton"]["subscribeCount"]
                            .as_str()
                            .map(String::from)
                    });
            }
        }
    }
    (name, description, subscribers)
}

fn classify_card(card: SearchCard, page: &mut ArtistPage) {
    let sub = card.subtitle.to_lowercase();
    if sub.starts_with("album") {
        page.albums.push(card);
    } else if sub.starts_with("single") || sub.starts_with("ep") {
        page.singles.push(card);
    } else if sub.starts_with("video") {
        page.videos.push(card);
    } else {
        // unclassified cards collect into the open generic shelf; open one
        // if none exists yet so early cards are not dropped
        match page.shelves.last_mut() {
            Some((_, items)) => items.push(card),
            None => page.shelves.push((String::new(), vec![card])),
        }
    }
}

pub fn parse_artist(body: &Value) -> ArtistPage {
    let mut page = ArtistPage {
        name: header(body).0,
        ..Default::default()
    };
    let (name, description, subscribers) = header(body);
    page.name = name;
    page.description = description;
    page.subscriber_count = subscribers;

    for section in sections(body) {
        // songs shelf: responsive list items, playable
        let shelf = &section["musicShelfRenderer"];
        if shelf.is_object() {
            let shelf_title = runs_text(&shelf["title"])
                .unwrap_or_default()
                .to_lowercase();
            if let Some(items) = shelf["contents"].as_array() {
                let cards: Vec<SearchCard> = items
                    .iter()
                    .filter_map(|i| card_from_any(&i["musicResponsiveListItemRenderer"]))
                    .collect();
                if shelf_title.contains("song") || shelf_title.contains("track") {
                    page.top_tracks.extend(cards);
                } else {
                    for card in cards {
                        classify_card(card, &mut page);
                    }
                }
            }
            continue;
        }

        // carousels: two-row items, grouped by their header title
        let carousel = &section["musicCarouselShelfRenderer"];
        if carousel.is_object() {
            let title =
                runs_text(&carousel["header"]["musicCarouselShelfBasicHeaderRenderer"]["title"])
                    .or_else(|| {
                        runs_text(&carousel["header"]["musicResponsiveHeaderRenderer"]["title"])
                    })
                    .unwrap_or_default();
            if let Some(items) = carousel["contents"].as_array() {
                let cards: Vec<SearchCard> = items
                    .iter()
                    .filter_map(|i| card_from_any(&i["musicTwoRowItemRenderer"]))
                    .collect();
                if cards.is_empty() {
                    continue;
                }
                page.shelves.push((title, Vec::new()));
                for card in cards {
                    classify_card(card, &mut page);
                }
            }
        }
    }
    page.shelves.retain(|(_, items)| !items.is_empty());
    page
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn artist_body() -> Value {
        json!({
            "contents": {
                "singleColumnBrowseResultsRenderer": {
                    "tabs": [{
                        "tabRenderer": {
                            "content": {
                                "sectionListRenderer": {
                                    "contents": [
                                        {
                                            "musicImmersiveHeaderRenderer": {
                                                "title": { "runs": [{ "text": "Marlowe Ivy" }] },
                                                "description": { "runs": [{ "text": "Dream pop duo" }] },
                                                "subscriptionButton": { "subscriberCountText": "12K" }
                                            }
                                        },
                                        {
                                            "musicShelfRenderer": {
                                                "title": { "runs": [{ "text": "Songs" }] },
                                                "contents": [
                                                    {
                                                        "musicResponsiveListItemRenderer": {
                                                            "flexColumns": [
                                                                { "musicResponsiveListItemFlexColumnRenderer": {
                                                                    "text": { "runs": [{ "text": "Cassette Sunrise" }] } } },
                                                                { "musicResponsiveListItemFlexColumnRenderer": {
                                                                    "text": { "runs": [{ "text": "Song" }] } } }
                                                            ],
                                                            "playlistItemData": { "videoId": "vid1" }
                                                        }
                                                    }
                                                ]
                                            }
                                        }
                                    ]
                                }
                            }
                        }
                    }]
                }
            }
        })
    }

    #[test]
    fn parses_header_and_top_tracks() {
        let page = parse_artist(&artist_body());
        assert_eq!(page.name, "Marlowe Ivy");
        assert_eq!(page.description.as_deref(), Some("Dream pop duo"));
        assert_eq!(page.subscriber_count.as_deref(), Some("12K"));
        assert_eq!(page.top_tracks.len(), 1);
        assert_eq!(page.top_tracks[0].title, "Cassette Sunrise");
        assert_eq!(page.top_tracks[0].video_id.as_deref(), Some("vid1"));
        assert!(page.albums.is_empty());
    }

    #[test]
    fn carousels_classify_by_subtitle() {
        let mut body = artist_body();
        let contents = body["contents"]["singleColumnBrowseResultsRenderer"]["tabs"][0]
            ["tabRenderer"]["content"]["sectionListRenderer"]["contents"]
            .as_array_mut()
            .unwrap();
        contents.push(json!({
            "musicCarouselShelfRenderer": {
                "header": { "musicCarouselShelfBasicHeaderRenderer": {
                    "title": { "runs": [{ "text": "Albums" }] } } },
                "contents": [
                    { "musicTwoRowItemRenderer": {
                        "title": { "runs": [{ "text": "Tape Hiss Lullaby" }] },
                        "subtitle": { "runs": [{ "text": "Album" }, { "text": " - 2026" }] },
                        "navigationEndpoint": { "browseEndpoint": { "browseId": "MPREb1" } }
                    } },
                    { "musicTwoRowItemRenderer": {
                        "title": { "runs": [{ "text": "Static B-side" }] },
                        "subtitle": { "runs": [{ "text": "Single" }] },
                        "navigationEndpoint": { "browseEndpoint": { "browseId": "MPREb2" } }
                    } },
                    { "musicTwoRowItemRenderer": {
                        "title": { "runs": [{ "text": "Live at the Dusk" }] },
                        "subtitle": { "runs": [{ "text": "Video" }] }
                    } }
                ]
            }
        }));
        let page = parse_artist(&body);
        assert_eq!(page.albums.len(), 1);
        assert_eq!(page.albums[0].browse_id.as_deref(), Some("MPREb1"));
        assert_eq!(page.singles.len(), 1);
        assert_eq!(page.videos.len(), 1);
        assert!(page.shelves.is_empty(), "all carousel cards classified");
    }
}
