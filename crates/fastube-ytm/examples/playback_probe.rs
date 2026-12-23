//! Live probe: why do some tracks take ~3 minutes to start? For each probe
//! title: search for the video, resolve /player, check whether an HLS
//! manifest exists, then time the full stream download both ways.
//! Run: cargo run -p fastube-ytm --example playback_probe

use std::path::PathBuf;
use std::time::Instant;

use fastube_ytm::{BrowserAuth, WebClient, audio_stream, search, stream_bytes};

const TITLES: [&str; 3] = [
    "Droguri Sau Vise II Oscar",
    "Bury the Light Casey Edwards Vergil",
    "Meshuggah Bleed",
];

#[tokio::main]
async fn main() -> fastube_ytm::Result<()> {
    let appdata = std::env::var("APPDATA").unwrap_or_default();
    let cookie_path = PathBuf::from(&appdata).join("fastube/cookies.json");
    let mut client = WebClient::new_bootstrapped().await?;
    client.set_auth(BrowserAuth::from_file(&cookie_path)?);

    for title in TITLES {
        println!("=== {title} ===");
        let result = search(&client, title).await?;
        let Some(card) = result
            .songs
            .iter()
            .chain(result.videos.iter())
            .find(|c| c.video_id.is_some())
            .cloned()
        else {
            println!("  no video result");
            continue;
        };
        let vid = card.video_id.unwrap();
        println!("  video {vid} {:?}", card.title);

        // resolve the playback stream, the app's exact Want::Play path
        let t = Instant::now();
        match audio_stream(&client, &vid, fastube_ytm::Want::Play).await {
            Ok(stream) => {
                println!(
                    "  resolve {:.1}s: itag={} hls={} size={}MB",
                    t.elapsed().as_secs_f32(),
                    stream.itag,
                    stream.hls_manifest_url.is_some(),
                    stream.size_bytes / 1_048_576
                );
                let t2 = Instant::now();
                match stream_bytes(&client, &stream).await {
                    Ok(bytes) => println!(
                        "  fetch ok: {} bytes in {:.1}s",
                        bytes.len(),
                        t2.elapsed().as_secs_f32()
                    ),
                    Err(e) => println!(
                        "  fetch error after {:.1}s: {e}",
                        t2.elapsed().as_secs_f32()
                    ),
                }
            }
            Err(e) => println!(
                "  resolve error after {:.1}s: {e}",
                t.elapsed().as_secs_f32()
            ),
        }
    }
    Ok(())
}
