//! Downloads: save YouTube's own AAC (m4a) or Opus (webm) streams, tagged,
//! into the configured folder, with a small index of what was saved.

use std::path::{Path, PathBuf};

use fastube_core::DownloadFormat;
use fastube_ytm::SearchCard;

/// One row of the downloads index (%APPDATA%\fastube\downloads.json).
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct IndexEntry {
    pub video_id: String,
    pub path: String,
    pub title: String,
    pub artist: String,
}

/// Load the index; a missing or broken file = empty.
pub fn load_index(path: &Path) -> Vec<IndexEntry> {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub fn save_index(path: &Path, entries: &[IndexEntry]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let bytes = serde_json::to_vec_pretty(entries).map_err(std::io::Error::other)?;
    std::fs::write(path, bytes)
}

/// Filesystem-safe "Artist - Title", no path separators or reserved chars.
pub fn sanitize_name(artist: &str, title: &str) -> String {
    let clean = |s: &str| -> String {
        s.chars()
            .map(|c| match c {
                '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => ' ',
                _ => c,
            })
            .collect::<String>()
            .trim()
            .to_owned()
    };
    let mut name = format!("{} - {}", clean(artist), clean(title));
    name.truncate(120);
    name
}

/// Resolve a card to (artist, title) for filenames and tags.
fn card_names(card: &SearchCard) -> (String, String) {
    // shelf subtitles join "artist · album · plays"; the artist is the
    // first piece
    let artist = card
        .subtitle
        .split(" · ")
        .next()
        .unwrap_or("Unknown artist")
        .trim()
        .to_owned();
    (artist, card.title.clone())
}

/// Download a card's stream and save it tagged. Returns the file path.
pub async fn download_card(
    client: &fastube_ytm::WebClient,
    card: &SearchCard,
    format: DownloadFormat,
    dir: &Path,
) -> Result<PathBuf, String> {
    let video_id = card
        .video_id
        .clone()
        .ok_or_else(|| "card has no video id".to_string())?;
    let want = match format {
        DownloadFormat::Opus => fastube_ytm::Want::Opus,
        // best AAC the account gets: 256k on Premium, 128k otherwise
        DownloadFormat::AacPremium => fastube_ytm::Want::Aac,
        DownloadFormat::Aac128 => fastube_ytm::Want::Aac128,
    };
    let stream = fastube_ytm::audio_stream(client, &video_id, want)
        .await
        .map_err(|e| e.to_string())?;
    if stream.is_live {
        return Err("stations and live streams are not supported".into());
    }
    // downloads need the progressive URL: the HLS path concatenates fMP4
    // segments, which lofty cannot parse for tagging
    if stream.url.is_empty() {
        return Err("no progressive stream URL for this track".into());
    }
    let bytes = client
        .http()
        .get(&stream.url)
        .send()
        .await
        .map_err(|e| format!("download: {e}"))?
        .error_for_status()
        .map_err(|e| format!("download: {e}"))?
        .bytes()
        .await
        .map_err(|e| format!("download: {e}"))?
        .to_vec();

    let (artist, title) = card_names(card);
    std::fs::create_dir_all(dir).map_err(|e| format!("create dir: {e}"))?;
    // YouTube serves Opus in a WebM container; lofty has no WebM tagging,
    // so those files keep their metadata in the filename only
    let taggable = !stream.opus;
    let ext = if stream.opus { "webm" } else { "m4a" };
    let path = dir.join(format!("{}.{}", sanitize_name(&artist, &title), ext));
    std::fs::write(&path, &bytes).map_err(|e| format!("write: {e}"))?;
    if taggable {
        let art = match card.thumbnail.as_deref() {
            Some(url) => fetch_thumbnail(client, url).await,
            None => None,
        };
        write_tags(&path, &artist, &title, art).map_err(|e| format!("tags: {e}"))?;
    }
    Ok(path)
}

/// Embed title/artist (+ cover art) into the saved m4a. Only called for
/// AAC/MP4 files; Opus/WebM keeps its metadata in the filename.
fn write_tags(
    path: &Path,
    artist: &str,
    title: &str,
    art: Option<Vec<u8>>,
) -> lofty::error::Result<()> {
    use lofty::config::{ParseOptions, WriteOptions};
    use lofty::file::TaggedFileExt;
    use lofty::prelude::*;
    use lofty::tag::{Tag, TagType};

    let mut file = lofty::probe::Probe::open(path)?
        .options(ParseOptions::new())
        .read()?;
    let mut tag = match file.tag_mut(TagType::Mp4Ilst) {
        Some(t) => t.clone(),
        None => Tag::new(TagType::Mp4Ilst),
    };
    tag.set_title(title.to_owned());
    tag.set_artist(artist.to_owned());
    if let Some(jpeg) = art
        && jpeg.starts_with(&[0xFF, 0xD8])
    {
        tag.push_picture(lofty::picture::Picture::new_unchecked(
            lofty::picture::PictureType::CoverFront,
            Some(lofty::picture::MimeType::Jpeg),
            None,
            jpeg,
        ));
    }
    file.insert_tag(tag);
    file.save_to_path(path, WriteOptions::default())
}

/// Best-effort cover fetch; a failed download just means no embedded art.
async fn fetch_thumbnail(client: &fastube_ytm::WebClient, url: &str) -> Option<Vec<u8>> {
    client
        .http()
        .get(url)
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await
        .ok()?
        .bytes()
        .await
        .ok()
        .map(|b| b.to_vec())
}

/// Append (or replace by video id) an entry and persist the index.
pub fn index_track(
    entries: &mut Vec<IndexEntry>,
    path: &Path,
    card: &SearchCard,
    index_path: &Path,
) -> std::io::Result<()> {
    let (artist, title) = card_names(card);
    entries.retain(|e| Some(&e.video_id) != card.video_id.as_ref());
    entries.push(IndexEntry {
        video_id: card.video_id.clone().unwrap_or_default(),
        path: path.display().to_string(),
        title,
        artist,
    });
    save_index(index_path, entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_removes_path_and_reserved_characters() {
        let name = sanitize_name("AC/DC", "Back In Black (HD)?*");
        assert!(!name.contains('/') && !name.contains('?') && !name.contains('*'));
        assert_eq!(name, "AC DC - Back In Black (HD)");
    }

    #[test]
    fn sanitize_truncates_long_names() {
        let long = "x".repeat(500);
        assert!(sanitize_name("a", &long).chars().count() <= 140);
    }

    #[test]
    fn index_replaces_same_video() {
        let mut entries = vec![IndexEntry {
            video_id: "v1".into(),
            path: "old".into(),
            title: "t".into(),
            artist: "a".into(),
        }];
        let dir = std::env::temp_dir().join(format!("fastube-dl-test-{}", std::process::id()));
        let index_path = dir.join("downloads.json");
        let card = SearchCard {
            title: "Song".into(),
            subtitle: "Artist · album".into(),
            video_id: Some("v1".into()),
            browse_id: None,
            playlist_id: None,
            thumbnail: None,
            aspect: None,
            duration: None,
            artist_id: None,
            album_id: None,
        };
        index_track(&mut entries, Path::new("new/path.m4a"), &card, &index_path).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].path, "new/path.m4a");
        assert_eq!(entries[0].artist, "Artist");
        let loaded = load_index(&index_path);
        assert_eq!(loaded.len(), 1);
        std::fs::remove_dir_all(dir).ok();
    }
}
