//! Live probe: thumbnail availability for home cards and library playlists,
//! plus a fetch check on the URLs the app's art pipeline would request.
//! Run: cargo run -p fastube-ytm --example art_probe

use std::path::PathBuf;

use fastube_ytm::{BrowserAuth, WebClient, YTMusicClient, home};

#[tokio::main]
async fn main() -> fastube_ytm::Result<()> {
    let appdata = std::env::var("APPDATA").unwrap_or_default();
    let cookie_path = PathBuf::from(&appdata).join("fastube/cookies.json");
    let auth = BrowserAuth::from_file(&cookie_path)?;

    // home shelves through the web client (same path the app uses)
    let mut web = WebClient::new_bootstrapped().await?;
    web.set_auth(BrowserAuth::from_file(&cookie_path)?);
    let shelves = home(&web).await?;
    println!("home: {} shelves", shelves.len());
    let mut missing = 0;
    let mut sample: Option<String> = None;
    for shelf in &shelves {
        let total = shelf.items.len();
        let with_thumb = shelf.items.iter().filter(|c| c.thumbnail.is_some()).count();
        if with_thumb < total {
            println!(
                "  shelf {:?}: {}/{} cards lack a thumbnail",
                shelf.title, with_thumb, total
            );
        }
        for c in &shelf.items {
            match &c.thumbnail {
                Some(u) if sample.is_none() => sample = Some(u.clone()),
                None => missing += 1,
                _ => {}
            }
        }
    }
    println!("home cards without thumbnail total: {missing}");
    let mut mixart: Option<String> = None;
    for c in shelves.iter().flat_map(|s| s.items.iter()) {
        if let Some(u) = &c.thumbnail
            && u.contains("mixart")
        {
            mixart = Some(u.clone());
            break;
        }
    }
    println!(
        "mixart thumb: {}",
        mixart.as_deref().unwrap_or("(none found)")
    );
    if let Some(u) = &sample {
        println!("sample thumb: {u}");
    }

    // library playlists through the authed InnerTube client
    let client = YTMusicClient::builder().with_browser_auth(auth).build()?;
    let playlists = client.get_library_playlists(Some(10)).await?;
    println!("library: {} playlists", playlists.len());
    for p in &playlists {
        let thumb = p
            .thumbnails
            .last()
            .map(|t| t.url.as_str())
            .unwrap_or("(none)");
        println!("  {:?} -> {}", p.title, thumb);
    }

    // dump the raw liked-playlists browse response for shape inspection
    let raw = client
        .send_request(
            "browse",
            serde_json::json!({ "browseId": "FEmusic_liked_playlists" }),
        )
        .await?;
    let dump = std::env::temp_dir().join("fastube_liked.json");
    std::fs::write(
        &dump,
        serde_json::to_string_pretty(&raw).unwrap_or_default(),
    )?;
    println!("raw dump: {}", dump.display());

    // fetch check on up to two urls (one home card, one library playlist)
    let http = reqwest::Client::new();
    for label_url in [
        ("home/plain", sample.as_deref()),
        ("home/appclient", sample.as_deref()),
        ("mixart/plain", mixart.as_deref()),
        ("mixart/appclient", mixart.as_deref()),
        (
            "library",
            playlists
                .first()
                .and_then(|p| p.thumbnails.last())
                .map(|t| t.url.as_str()),
        ),
    ] {
        let Some(url) = label_url.1 else {
            println!("fetch check [{}]: no url", label_url.0);
            continue;
        };
        let status = if label_url.0.ends_with("appclient") {
            web_probe(&web.http().clone(), url).await
        } else {
            web_probe(&http, url).await
        };
        println!("fetch check [{}]: {}", label_url.0, status);
    }
    Ok(())
}

async fn web_probe(http: &reqwest::Client, url: &str) -> String {
    match http.get(url).send().await {
        Ok(resp) => {
            let st = resp.status();
            let ct = resp
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("?")
                .to_owned();
            let len = resp.bytes().await.map(|b| b.len()).unwrap_or(0);
            format!("{st} {ct} {len} bytes")
        }
        Err(e) => format!("error: {e}"),
    }
}
