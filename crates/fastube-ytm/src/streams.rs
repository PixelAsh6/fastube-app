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
    /// A saved .m4a download: AAC only.
    Aac,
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

/// Fetch the raw `/player` response for a video.
pub async fn player(http: &reqwest::Client, video_id: &str) -> Result<Value> {
    let mut body = player_context();
    body["videoId"] = json!(video_id);
    let resp = http
        .post(PLAYER_URL)
        .header("User-Agent", UA)
        .header("X-YouTube-Client-Name", VISIONOS_CLIENT_ID.to_string())
        .header("X-YouTube-Client-Version", VISIONOS_CLIENT_VERSION)
        .timeout(std::time::Duration::from_secs(12))
        .json(&body)
        .send()
        .await
        .map_err(Error::Http)?
        .error_for_status()
        .map_err(Error::Http)?;
    let value: Value = resp.json().await.map_err(Error::Http)?;
    if let Some(status) = value["playabilityStatus"]["status"].as_str() {
        if status != "OK" {
            return Err(Error::Protocol(format!(
                "playabilityStatus {status}: {}",
                value["playabilityStatus"]["reason"].as_str().unwrap_or("?")
            )));
        }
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
pub async fn audio_stream(http: &reqwest::Client, video_id: &str, want: Want) -> Result<Stream> {
    let resp = player(http, video_id).await?;
    pick_audio(&resp, want)
}

/// Pick the format for `want` from an already-fetched player response.
pub fn pick_audio(resp: &Value, want: Want) -> Result<Stream> {
    let formats = audio_formats(resp);
    let by_itag = |itag: u64| {
        formats
            .iter()
            .rev()
            .find(|f| f["itag"].as_u64() == Some(itag))
    };
    let candidates: Vec<&Value> = match want {
        Want::Play => formats.clone(),
        Want::Aac => formats
            .iter()
            .rev()
            .filter(|f| !f["mimeType"].as_str().unwrap_or_default().contains("opus"))
            .rev()
            .cloned()
            .collect(),
        Want::Opus => {
            let opus = formats
                .iter()
                .rev()
                .find(|f| f["mimeType"].as_str().unwrap_or_default().contains("opus"))
                .cloned();
            let aac = by_itag(140).cloned();
            return opus
                .or(aac)
                .or(formats.last().cloned())
                .and_then(|f| into_stream(resp, f))
                .ok_or_else(|| Error::Protocol("no usable audio format".into()));
        }
    };
    // Play prefers Opus 251, then AAC 140, then the best remaining.
    let pick = match want {
        Want::Play => by_itag(251)
            .cloned()
            .or_else(|| by_itag(140).cloned())
            .or_else(|| candidates.last().cloned()),
        _ => candidates.last().cloned(),
    };
    pick.and_then(|f| into_stream(resp, f))
        .ok_or_else(|| Error::Protocol("no usable audio format".into()))
}
