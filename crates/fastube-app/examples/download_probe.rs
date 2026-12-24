//! Live probe: download one track per format, verify files + tags exist.
//! Run: cargo run -p fastube-app --example download_probe -- [aac|premium|opus]

use std::path::PathBuf;

use fastube_app::downloads::{self, sanitize_name};
use fastube_core::{DownloadFormat, Settings};
use fastube_ytm::{BrowserAuth, SearchCard, WebClient};

fn card(title: &str, video_id: &str) -> SearchCard {
    SearchCard {
        title: title.to_owned(),
        subtitle: "Test Artist · 1M plays".to_owned(),
        video_id: Some(video_id.to_owned()),
        browse_id: None,
        playlist_id: None,
        thumbnail: Some("https://i.ytimg.com/vi/dQw4w9WgXcQ/mqdefault.jpg".to_owned()),
        aspect: None,
        duration: None,
        artist_id: None,
        album_id: None,
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let format = match std::env::args().nth(1).as_deref() {
        Some("opus") => DownloadFormat::Opus,
        Some("premium") => DownloadFormat::AacPremium,
        _ => DownloadFormat::Aac128,
    };
    let mut client = WebClient::new_bootstrapped().await?;
    let appdata = std::env::var("APPDATA").unwrap_or_default();
    if let Ok(auth) = BrowserAuth::from_file("cookies.json")
        .or_else(|_| BrowserAuth::from_file(PathBuf::from(&appdata).join("fastube/cookies.json")))
    {
        println!("using cookies");
        client.set_auth(auth);
    }
    let dir = std::env::temp_dir().join(format!("fastube-dl-probe-{}", std::process::id()));
    let card = card("Never Gonna Give You Up", "dQw4w9WgXcQ");
    let path = downloads::download_card(&client, &card, format, &dir).await?;
    println!("saved {}", path.display());
    assert!(path.exists());
    let expected = format!(
        "{}.{}",
        sanitize_name("Test Artist", &card.title),
        if format == DownloadFormat::Opus {
            "webm"
        } else {
            "m4a"
        }
    );
    assert_eq!(path.file_name().unwrap().to_string_lossy(), expected);
    assert!(std::fs::metadata(&path)?.len() > 100_000, "file too small");

    // tags: lofty cannot parse WebM, so only the m4a path asserts them
    if format == DownloadFormat::Opus {
        println!(
            "opus/webm saved untagged (metadata in filename), {} bytes",
            std::fs::metadata(&path)?.len()
        );
    } else {
        use lofty::prelude::*;
        let file = lofty::probe::Probe::open(&path)?.read()?;
        let tag = file.primary_tag().or_else(|| file.tags().first()).unwrap();
        assert_eq!(tag.title().unwrap(), card.title);
        assert_eq!(tag.artist().unwrap(), "Test Artist");
        let pic_count = tag.pictures().len();
        println!(
            "tags ok: title + artist, {pic_count} pictures, {} bytes",
            std::fs::metadata(&path)?.len()
        );
        assert!(pic_count >= 1, "m4a should embed cover art");
    }

    // index roundtrip
    let index_path = dir.join("downloads.json");
    let mut entries = downloads::load_index(&index_path);
    downloads::index_track(&mut entries, &path, &card, &index_path)?;
    assert_eq!(downloads::load_index(&index_path).len(), 1);

    std::fs::remove_dir_all(dir).ok();
    println!("probe OK ({format:?})");
    let _ = Settings::default();
    Ok(())
}
