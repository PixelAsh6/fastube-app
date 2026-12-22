//! Live probe: times an HLS playback path (manifest -> segments -> decode)
//! against the throttled progressive URLs. Run:
//! cargo run -p fastube-ytm --example hls_probe -- <video_id>

use std::time::Instant;

use fastube_ytm::{BrowserAuth, WebClient, player};

#[tokio::main]
async fn main() -> fastube_ytm::Result<()> {
    let video_id = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "dQw4w9WgXcQ".into());
    let mut client = WebClient::new_bootstrapped().await?;
    let appdata = std::env::var("APPDATA").unwrap_or_default();
    if let Ok(auth) = BrowserAuth::from_file("cookies.json").or_else(|_| {
        BrowserAuth::from_file(std::path::PathBuf::from(appdata).join("fastube/cookies.json"))
    }) {
        println!("using cookies from file");
        client.set_auth(auth);
    }
    let resp = player(&client, &video_id).await?;
    let manifest_url = resp["streamingData"]["hlsManifestUrl"]
        .as_str()
        .ok_or_else(|| fastube_ytm::Error::Protocol("no hls manifest in response".into()))?
        .to_owned();

    let t0 = Instant::now();
    let master = client
        .http()
        .get(&manifest_url)
        .send()
        .await?
        .text()
        .await?;
    println!(
        "master manifest {} bytes in {:?}",
        master.len(),
        t0.elapsed()
    );

    // master lists variants: pick the highest-bandwidth media playlist
    let best = master
        .lines()
        .filter_map(|l| {
            let l = l.trim();
            if l.starts_with('#') || l.is_empty() {
                return None;
            }
            let bw: u64 = master
                .lines()
                .filter(|p| p.starts_with("#EXT-X-STREAM-INF"))
                .filter_map(|p| {
                    p.split("BANDWIDTH=")
                        .nth(1)?
                        .split(',')
                        .next()?
                        .parse()
                        .ok()
                })
                .max()
                .unwrap_or(0);
            Some((l.to_owned(), bw))
        })
        .max_by_key(|(_, bw)| *bw)
        .map(|(url, _)| url)
        .ok_or_else(|| fastube_ytm::Error::Protocol("no variant in master manifest".into()))?;
    let media_url = if best.starts_with("http") {
        best
    } else {
        let base = manifest_url.rsplit_once('/').map(|(b, _)| b).unwrap_or("");
        format!("{base}/{best}")
    };

    let t1 = Instant::now();
    let media = client.http().get(&media_url).send().await?.text().await?;
    let segments: Vec<&str> = media
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect();
    println!(
        "media playlist: {} segments in {:?}",
        segments.len(),
        t1.elapsed()
    );

    let t2 = Instant::now();
    let mut bytes = Vec::new();
    let base = media_url.rsplit_once('/').map(|(b, _)| b).unwrap_or("");
    for (i, seg) in segments.iter().enumerate() {
        let url = if seg.starts_with("http") {
            (*seg).to_owned()
        } else {
            format!("{base}/{seg}")
        };
        let chunk = client
            .http()
            .get(&url)
            .send()
            .await?
            .error_for_status()?
            .bytes()
            .await?;
        bytes.extend_from_slice(&chunk);
        if i == 4 {
            println!(
                "  first 5 segments: {} bytes in {:?}",
                bytes.len(),
                t2.elapsed()
            );
        }
    }
    let dl = t2.elapsed();
    println!(
        "downloaded {} bytes in {:?} ({:.0} kB/s)",
        bytes.len(),
        dl,
        bytes.len() as f64 / 1024.0 / dl.as_secs_f64().max(0.001)
    );

    let track = fastube_audio::decode::decode_bytes(bytes, "aac")
        .map_err(|e| fastube_ytm::Error::Protocol(format!("decode failed: {e}")))?;
    println!(
        "decoded: {} s, {} Hz, {} ch",
        track.duration.as_secs_f32(),
        track.sample_rate,
        track.channels,
    );
    Ok(())
}
