//! Audio stream resolution via the InnerTube `/player` endpoint with the
//! visionOS client. As of late 2026 this client returns plain (unciphered)
//! stream URLs that need no signature solving and no PO token, which is why it
//! is the primary playback path. Facts referenced from yt-dlp's public
//! `visionos` extractor; update together when YouTube changes the client.

use serde_json::{Value, json};

use crate::error::{Error, Result};

pub const VISIONOS_CLIENT_NAME: &str = "VISIONOS";
pub const VISIONOS_CLIENT_VERSION: &str = "1.02";
pub const VISIONOS_CLIENT_ID: u32 = 101;
pub const PLAYER_URL: &str = "https://youtubei.googleapis.com/youtubei/v1/player?prettyPrint=false";
pub const UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15";

/// What the caller wants out of a stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want {
    /// Playback: best sounding audio (Opus preferred, AAC as fallback).
    Play,
    /// A saved .m4a download: best AAC the account gets (256k on Premium).
    Aac,
    /// A saved .m4a download pinned to the free-tier 128k encode.
    Aac128,
    /// A saved .opus download: Opus first, AAC where the song has none.
    Opus,
}

/// One resolved audio stream.
#[derive(Clone, Debug)]
pub struct Stream {
    pub url: String,
    pub size_bytes: u64,
    pub duration_ms: u64,
    /// dB relative to YouTube's -14 LUFS target; positive = louder than target.
    pub loudness_db: Option<f32>,
    /// True for Opus (WebM container), false for AAC (MP4).
    pub opus: bool,
    pub itag: u32,
    pub bitrate: Option<u64>,
    /// HLS manifest URL, present when the progressive URL is unavailable
    /// (the 1 MiB cut-off experiment on some networks).
    pub hls_manifest_url: Option<String>,
    /// True for live streams/stations: only a sliding window downloads,
    /// playback cannot be complete.
    pub is_live: bool,
}

fn player_context() -> Value {
    json!({
        "context": {
            "client": {
                "clientName": VISIONOS_CLIENT_NAME,
                "clientVersion": VISIONOS_CLIENT_VERSION,
                "deviceMake": "Apple",
                "deviceModel": "Vision Pro",
                "osName": "visionOS",
                "osVersion": "1.3",
                "hl": "en",
                "gl": "US",
            }
        },
        "contentCheckOk": true,
        "racyCheckOk": true,
    })
}

/// Fetch the raw `/player` response for a video. Signed-in clients (cookies
/// with SAPISIDHASH) skip YouTube's bot check, which blocks anonymous
/// VISIONOS requests on many networks; the session's visitor data rides along.
pub async fn player(client: &crate::web::WebClient, video_id: &str) -> Result<Value> {
    let mut body = player_context();
    body["context"]["client"]["visitorData"] = json!(client.visitor_data());
    body["videoId"] = json!(video_id);
    let mut req = client
        .http()
        .post(PLAYER_URL)
        .header("User-Agent", UA)
        .header("X-YouTube-Client-Name", VISIONOS_CLIENT_ID.to_string())
        .header("X-YouTube-Client-Version", VISIONOS_CLIENT_VERSION)
        .timeout(std::time::Duration::from_secs(12));
    if let Some(auth) = client.auth() {
        req = req
            .header("Authorization", auth.get_authorization()?)
            .header("Cookie", &auth.cookie)
            .header("X-Goog-AuthUser", &auth.x_goog_authuser)
            .header("X-Origin", &auth.origin);
    }
    let resp = req
        .json(&body)
        .send()
        .await
        .map_err(Error::Http)?
        .error_for_status()
        .map_err(Error::Http)?;
    let value: Value = resp.json().await.map_err(Error::Http)?;
    if let Some(status) = value["playabilityStatus"]["status"].as_str()
        && status != "OK"
    {
        return Err(Error::Protocol(format!(
            "playabilityStatus {status}: {}",
            value["playabilityStatus"]["reason"].as_str().unwrap_or("?")
        )));
    }
    Ok(value)
}

fn format_bitrate(format: &Value) -> Option<u64> {
    format["averageBitrate"]
        .as_u64()
        .or(format["bitrate"].as_u64())
        .filter(|b| *b > 0)
}

fn format_loudness(resp: &Value, format: &Value) -> Option<f32> {
    format["loudnessDb"].as_f64().map(|v| v as f32).or_else(|| {
        let audio = &resp["playerConfig"]["audioConfig"];
        let track = audio["trackAbsoluteLoudnessLkfs"]
            .as_f64()
            .or(audio["perceptualLoudnessDb"].as_f64())?;
        Some((track - audio["loudnessTargetLkfs"].as_f64().unwrap_or(-14.0)) as f32)
    })
}

fn into_stream(resp: &Value, format: &Value) -> Option<Stream> {
    let url = format["url"].as_str()?.to_owned();
    let mime = format["mimeType"].as_str().unwrap_or_default();
    Some(Stream {
        url,
        size_bytes: format["contentLength"].as_u64().unwrap_or(0),
        duration_ms: format["approxDurationMs"].as_u64().unwrap_or(0),
        loudness_db: format_loudness(resp, format),
        opus: mime.contains("opus") || mime.contains("webm"),
        itag: format["itag"].as_u64()? as u32,
        bitrate: format_bitrate(format),
        hls_manifest_url: resp["streamingData"]["hlsManifestUrl"]
            .as_str()
            .map(str::to_owned),
        is_live: resp["videoDetails"]["isLiveContent"]
            .as_bool()
            .unwrap_or(false),
    })
}

/// The audio-only formats of a player response, best bitrate first.
pub fn audio_formats(resp: &Value) -> Vec<&Value> {
    let mut formats: Vec<&Value> = resp["streamingData"]["adaptiveFormats"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|f| {
                    f["mimeType"]
                        .as_str()
                        .is_some_and(|m| m.starts_with("audio"))
                        && f["url"].is_string()
                })
                .collect()
        })
        .unwrap_or_default();
    formats.sort_by_key(|f| std::cmp::Reverse(format_bitrate(f).unwrap_or(0)));
    formats
}

/// Resolve one audio stream for `video_id`, honouring `want`.
pub async fn audio_stream(
    client: &crate::web::WebClient,
    video_id: &str,
    want: Want,
) -> Result<Stream> {
    let resp = player(client, video_id).await?;
    pick_audio(&resp, want)
}

/// Pick the format for `want` from an already-fetched player response.
/// `audio_formats` returns best-bitrate-first, so "best of a kind" is the
/// first match; itag picks are exact so order is irrelevant there.
pub fn pick_audio(resp: &Value, want: Want) -> Result<Stream> {
    let formats = audio_formats(resp);
    let is_opus = |f: &Value| f["mimeType"].as_str().is_some_and(|m| m.contains("opus"));
    let by_itag = |itag: u64| {
        formats
            .iter()
            .find(|f| f["itag"].as_u64() == Some(itag))
            .cloned()
    };
    let best_aac = || formats.iter().find(|f| !is_opus(f)).cloned();
    // Play prefers Opus 251, then AAC 140, then the best remaining.
    // Downloads take the best of the requested kind, AAC 140 as fallback.
    let pick = match want {
        Want::Play => by_itag(251)
            .or_else(|| by_itag(140))
            .or_else(|| formats.first().cloned()),
        // Aac is the .m4a download contract: error rather than hand back a
        // different container. Aac128 pins the free-tier encode for the
        // "no premium" setting even on Premium accounts.
        Want::Aac => best_aac(),
        Want::Aac128 => by_itag(140),
        Want::Opus => formats
            .iter()
            .find(|f| is_opus(f))
            .cloned()
            .or_else(|| by_itag(140))
            .or_else(|| formats.first().cloned()),
    };
    pick.and_then(|f| into_stream(resp, f))
        .ok_or_else(|| Error::Protocol("no usable audio format".into()))
}

/// Download a resolved stream's full bytes. Prefers the HLS manifest when the
/// player response carries one: googlevideo throttles progressive URLs hard
/// on some accounts/networks (the 1 MiB experiment), while HLS segments run
/// full speed. Falls back to the progressive URL otherwise.
pub async fn stream_bytes(client: &crate::web::WebClient, stream: &Stream) -> Result<Vec<u8>> {
    if let Some(manifest_url) = &stream.hls_manifest_url {
        return hls_bytes(client, manifest_url).await;
    }
    let bytes = client
        .http()
        .get(&stream.url)
        .send()
        .await
        .map_err(Error::Http)?
        .error_for_status()
        .map_err(Error::Http)?
        .bytes()
        .await
        .map_err(Error::Http)?
        .to_vec();
    Ok(bytes)
}

async fn hls_bytes(client: &crate::web::WebClient, manifest_url: &str) -> Result<Vec<u8>> {
    let master = client
        .http()
        .get(manifest_url)
        .send()
        .await
        .map_err(Error::Http)?
        .text()
        .await
        .map_err(Error::Http)?;

    // pick the highest-bandwidth audio-only variant (codec string carries
    // mp4a for AAC); the manifest also lists video variants we must skip
    let mut best: Option<(u64, String)> = None;
    let mut attrs: Option<String> = None;
    for line in master.lines() {
        let line = line.trim();
        if let Some(a) = line.strip_prefix("#EXT-X-STREAM-INF:") {
            attrs = Some(a.to_owned());
            continue;
        }
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let uri = line.to_owned();
        let info = attrs.take().unwrap_or_default();
        let codecs = info
            .split("CODECS=\"")
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .unwrap_or_default();
        // audio-only: every codec in the variant is an mp4a track; muxed
        // video variants also mention mp4a and must be skipped
        let audio_only = codecs
            .split(',')
            .filter(|c| !c.trim().is_empty())
            .all(|c| c.trim().starts_with("mp4a"))
            && codecs.contains("mp4a");
        if !audio_only {
            continue;
        }
        let bw: u64 = info
            .split("BANDWIDTH=")
            .nth(1)
            .and_then(|rest| rest.split(',').next())
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        if best.as_ref().is_none_or(|(b, _)| bw > *b) {
            best = Some((bw, uri));
        }
    }
    let variant = match best {
        Some((_, v)) => v,
        None => {
            // no audio-only STREAM-INF variant: audio rides on EXT-X-MEDIA
            // renditions instead; prefer the default one
            master
                .lines()
                .filter_map(|l| l.trim().strip_prefix("#EXT-X-MEDIA:"))
                .filter(|m| m.contains("TYPE=AUDIO"))
                .map(|m| (m.contains("DEFAULT=YES"), m.to_owned()))
                .max_by_key(|(default, _)| *default)
                .and_then(|(_, m)| {
                    m.split("URI=\"")
                        .nth(1)
                        .and_then(|r| r.split('"').next())
                        .map(str::to_owned)
                })
                .ok_or_else(|| {
                    Error::Protocol("no audio rendition in HLS master manifest".into())
                })?
        }
    };
    let media_url = join_url(manifest_url, &variant);

    let media = client
        .http()
        .get(&media_url)
        .send()
        .await
        .map_err(Error::Http)?
        .text()
        .await
        .map_err(Error::Http)?;
    // fMP4 playlists carry an init segment before the media segments;
    // concatenating init + segments yields a stream symphonia can probe
    let init = media
        .lines()
        .find_map(|l| l.trim().strip_prefix("#EXT-X-MAP:"))
        .and_then(|m| m.split("URI=\"").nth(1))
        .and_then(|rest| rest.split('"').next())
        .map(|uri| uri.to_owned());

    let mut bytes = Vec::new();
    if let Some(uri) = init {
        let url = join_url(&media_url, &uri);
        let chunk = client
            .http()
            .get(&url)
            .send()
            .await
            .map_err(Error::Http)?
            .error_for_status()
            .map_err(Error::Http)?
            .bytes()
            .await
            .map_err(Error::Http)?;
        bytes.extend_from_slice(&chunk);
    }
    let seg_urls: Vec<String> = media
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|seg| join_url(&media_url, seg))
        .collect();
    if seg_urls.is_empty() {
        return Err(Error::Protocol("HLS media playlist had no segments".into()));
    }
    // googlevideo rate-limits each connection to a few dozen kB/s; fetch
    // segments in parallel batches so a full track lands in seconds
    let http = client.http().clone();
    let mut fetched: Vec<(usize, Vec<u8>)> = Vec::with_capacity(seg_urls.len());
    for start in (0..seg_urls.len()).step_by(8) {
        let end = (start + 8).min(seg_urls.len());
        let mut set = tokio::task::JoinSet::new();
        for (i, url) in seg_urls[start..end].iter().enumerate() {
            let http = http.clone();
            let url = url.clone();
            let idx = start + i;
            set.spawn(async move {
                let chunk = http
                    .get(&url)
                    .send()
                    .await
                    .map_err(Error::Http)?
                    .error_for_status()
                    .map_err(Error::Http)?
                    .bytes()
                    .await
                    .map_err(Error::Http)?
                    .to_vec();
                Ok::<(usize, Vec<u8>), Error>((idx, chunk))
            });
        }
        while let Some(joined) = set.join_next().await {
            match joined {
                Ok(res) => fetched.push(res?),
                Err(e) => {
                    return Err(Error::Protocol(format!("segment task failed: {e}")));
                }
            }
        }
    }
    fetched.sort_by_key(|(i, _)| *i);
    for (_, chunk) in &fetched {
        bytes.extend_from_slice(chunk);
    }
    Ok(bytes)
}

/// Resolve a (possibly relative) playlist/segment reference against its
/// manifest URL. YouTube HLS URLs are usually absolute already.
fn join_url(base: &str, tail: &str) -> String {
    if tail.starts_with("http") {
        return tail.to_owned();
    }
    match base.rsplit_once('/') {
        Some((root, _)) => format!("{root}/{tail}"),
        None => tail.to_owned(),
    }
}
