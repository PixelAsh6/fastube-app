//! Live probe: resolves one stream for a video and prints what came back.
//! Run: cargo run -p fastube-ytm --example stream_probe -- <video_id>

use fastube_ytm::{Want, audio_stream};

#[tokio::main]
async fn main() -> fastube_ytm::Result<()> {
    let video_id = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "dQw4w9WgXcQ".into());
    let http = reqwest::Client::new();
    let stream = audio_stream(&http, &video_id, Want::Play).await?;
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
