//! Live probe: resolve the AAC stream, download it, decode it. The same path
//! the app's worker takes, headless. Run:
//! cargo run -p fastube-ytm --example decode_probe -- <video_id>

use fastube_audio::decode::decode_bytes;
use fastube_ytm::{BrowserAuth, Want, WebClient, audio_stream, stream_bytes};

#[tokio::main]
async fn main() -> fastube_ytm::Result<()> {
    let video_id = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "dQw4w9WgXcQ".into());
    let mut client = WebClient::new_bootstrapped().await?;
    let appdata = std::env::var("APPDATA").unwrap_or_default();
    let path = std::path::PathBuf::from(appdata).join("fastube/cookies.json");
    if let Ok(auth) =
        BrowserAuth::from_file("cookies.json").or_else(|_| BrowserAuth::from_file(&path))
    {
        println!("using cookies from file");
        client.set_auth(auth);
    }
    let stream = audio_stream(&client, &video_id, Want::Aac).await?;
    println!(
        "itag={} opus={} hls={}",
        stream.itag,
        stream.opus,
        stream.hls_manifest_url.is_some()
    );
    let t = std::time::Instant::now();
    let bytes = stream_bytes(&client, &stream).await?;
    println!("downloaded {} bytes in {:?}", bytes.len(), t.elapsed());
    let track = decode_bytes(bytes.to_vec(), "m4a")
        .map_err(|e| fastube_ytm::Error::Protocol(format!("decode failed: {e}")))?;
    println!(
        "decoded: {} s, {} Hz, {} ch, {} samples",
        track.duration.as_secs_f32(),
        track.sample_rate,
        track.channels,
        track.samples.len(),
    );
    Ok(())
}
