//! Live probe: resolves one stream for a video and prints what came back.
//! Run: cargo run -p fastube-ytm --example stream_probe -- <video_id>

use fastube_ytm::{BrowserAuth, Want, WebClient, audio_stream};

#[tokio::main]
async fn main() -> fastube_ytm::Result<()> {
    let video_id = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "dQw4w9WgXcQ".into());
    let want = match std::env::args().nth(2).as_deref() {
        Some("aac") => Want::Aac,
        Some("opus") => Want::Opus,
        _ => Want::Play,
    };
    let mut client = WebClient::new_bootstrapped().await?;
    // cookies file (headers.json shape) next to the probe or in %APPDATA%
    let appdata = std::env::var("APPDATA").unwrap_or_default();
    let path = std::path::PathBuf::from(appdata).join("fastube/cookies.json");
    if let Ok(auth) =
        BrowserAuth::from_file("cookies.json").or_else(|_| BrowserAuth::from_file(&path))
    {
        println!("using cookies from file");
        client.set_auth(auth);
    }
    let stream = audio_stream(&client, &video_id, want).await?;
    println!(
        "itag={} opus={} size={}MB dur={}s bitrate={:?} loudness={:?} hls={:?}",
        stream.itag,
        stream.opus,
        stream.size_bytes / 1_048_576,
        stream.duration_ms / 1000,
        stream.bitrate,
        stream.loudness_db,
        stream.hls_manifest_url.is_some(),
    );
    println!("url ok: {}", stream.url.starts_with("https://"));
    Ok(())
}
