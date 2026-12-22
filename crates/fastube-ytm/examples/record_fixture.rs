//! Records a scrubbed live response into tests/fixtures for offline tests.
//! Run: cargo run -p fastube-ytm --example record_fixture -- <kind> [arg]
//! Kinds: search <query>, suggestions <input>, player <video_id>, home,
//! artist <channel_id>, album <album_id>, playlist <playlist_id>, next <video_id>

use std::fs;

use fastube_ytm::{BrowserAuth, WebClient, audio_formats, player};

#[tokio::main]
async fn main() -> fastube_ytm::Result<()> {
    let kind = std::env::args().nth(1).unwrap_or_default();
    let arg = std::env::args().nth(2).unwrap_or_default();
    let mut client = WebClient::new_bootstrapped().await?;
    let appdata = std::env::var("APPDATA").unwrap_or_default();
    if let Ok(auth) = BrowserAuth::from_file("cookies.json").or_else(|_| {
        BrowserAuth::from_file(std::path::PathBuf::from(appdata).join("fastube/cookies.json"))
    }) {
        client.set_auth(auth);
    }
    let (name, body): (String, serde_json::Value) = match kind.as_str() {
        "search" => {
            let r = client
                .post("search", serde_json::json!({ "query": arg }))
                .await?;
            (format!("search_{arg}"), r)
        }
        "suggestions" => {
            let r = client
                .post(
                    "music/get_search_suggestions",
                    serde_json::json!({ "input": arg }),
                )
                .await?;
            (format!("suggestions_{arg}"), r)
        }
        "player" => {
            let r = player(&client, &arg).await?;
            (format!("player_{arg}"), r)
        }
        "home" => {
            let r = client
                .post("browse", serde_json::json!({ "browseId": "FEmusic_home" }))
                .await?;
            ("home".to_string(), r)
        }
        "album" => {
            let r = client
                .post("browse", serde_json::json!({ "browseId": arg }))
                .await?;
            (format!("album_{arg}"), r)
        }
        "artist" => {
            let r = client
                .post(
                    "browse",
                    serde_json::json!({ "browseId": arg, "filter": "song" }),
                )
                .await?;
            (format!("artist_{arg}"), r)
        }
        "playlist" => {
            let browse = if arg.starts_with("VL") {
                arg.clone()
            } else {
                format!("VL{arg}")
            };
            let r = client
                .post("browse", serde_json::json!({ "browseId": browse }))
                .await?;
            (format!("playlist_{arg}"), r)
        }
        "next" => {
            let http = reqwest::Client::new();
            let _ = http;
            let r = client
                .post("next", serde_json::json!({ "videoId": arg }))
                .await?;
            (format!("next_{arg}"), r)
        }
        other => {
            eprintln!("unknown or auth-gated kind: {other} (library/history need cookies)");
            std::process::exit(2);
        }
    };

    let scrub = |mut v: serde_json::Value| -> serde_json::Value {
        if let Some(o) = v.as_object_mut() {
            o.remove("trackingParams");
        }
        v
    };
    let mut body = scrub(body);
    // drop the echo of our visitor data and any tracking blobs
    if let Some(ctx) = body["responseContext"].as_object_mut() {
        ctx.remove("serviceTrackingParams");
        ctx.remove("maxAgeSeconds");
    }
    let _ = audio_formats(&body); // touch for streams fixtures so a missing streamingData fails loudly
    let manifest = env!("CARGO_MANIFEST_DIR");
    let dir = format!("{manifest}/tests/fixtures");
    fs::create_dir_all(&dir)?;
    let safe_name: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .collect();
    let path = format!("{dir}/{safe_name}.json");
    fs::write(&path, serde_json::to_string_pretty(&body)?)?;
    println!("wrote {path}");
    Ok(())
}
