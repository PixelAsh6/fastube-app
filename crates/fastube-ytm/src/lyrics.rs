//! Synced lyrics from LRCLIB (free, keyless public API). Synced LRC is
//! preferred; plain (unsynced) text is the fallback; unknown tracks return
//! None so the UI can show an honest empty state.

use serde_json::Value;

use crate::error::Result;
use crate::web::WebClient;

#[derive(Clone, Debug, Default)]
pub struct Lyrics {
    /// (time seconds, line) sorted by time; None when only plain text exists
    pub synced: Option<Vec<(f64, String)>>,
    pub plain: Option<String>,
}

/// Fetch lyrics for a track. `Ok(None)` = no lyrics known to LRCLIB.
/// Tries the strict get endpoint first, then a free-text search (artist
/// names from shelf subtitles often carry feat-credit noise).
pub async fn fetch(client: &WebClient, artist: &str, title: &str) -> Result<Option<Lyrics>> {
    let get_url = format!(
        "https://lrclib.net/api/get?artist_name={}&track_name={}",
        urlencode(artist),
        urlencode(title)
    );
    if let Some(l) = fetch_url(client, &get_url).await? {
        return Ok(Some(l));
    }
    let q = format!("{artist} {title}");
    let search_url = format!("https://lrclib.net/api/search?q={}", urlencode(&q));
    if let Some(v) = fetch_json(client, &search_url).await?
        && let Some(list) = v.as_array()
    {
        // first hit that actually carries synced or plain text
        for hit in list {
            let synced = hit["syncedLyrics"].as_str().and_then(parse_lrc);
            let plain = hit["plainLyrics"]
                .as_str()
                .map(str::to_owned)
                .filter(|s| !s.trim().is_empty());
            if synced.is_some() || plain.is_some() {
                return Ok(Some(Lyrics { synced, plain }));
            }
        }
    }
    Ok(None)
}

async fn fetch_json(client: &WebClient, url: &str) -> Result<Option<Value>> {
    let resp = client
        .http()
        .get(url)
        .header(
            "User-Agent",
            "fastube/0.1 (https://github.com/PixelAsh6/fastube-app)",
        )
        .send()
        .await?;
    if !resp.status().is_success() {
        return Ok(None);
    }
    Ok(resp.json().await.ok())
}

async fn fetch_url(client: &WebClient, url: &str) -> Result<Option<Lyrics>> {
    let Some(v) = fetch_json(client, url).await? else {
        return Ok(None);
    };
    let synced = v["syncedLyrics"].as_str().and_then(parse_lrc);
    let plain = v["plainLyrics"]
        .as_str()
        .map(str::to_owned)
        .filter(|s| !s.trim().is_empty());
    if synced.is_none() && plain.is_none() {
        return Ok(None);
    }
    Ok(Some(Lyrics { synced, plain }))
}

/// Parse an LRC payload: "[mm:ss.xx] text" lines (multiple stamps per line
/// allowed, hours forms tolerated). Returns lines sorted by time.
fn parse_lrc(raw: &str) -> Option<Vec<(f64, String)>> {
    let mut out: Vec<(f64, String)> = Vec::new();
    for line in raw.lines() {
        let mut rest = line.trim();
        let mut times: Vec<f64> = Vec::new();
        while rest.starts_with('[') {
            let Some(end) = rest.find(']') else { break };
            let stamp = &rest[1..end];
            let parts: Vec<&str> = stamp.split(':').collect();
            match parts.len() {
                2 | 3 => {
                    let m: f64 = parts[0].parse().ok()?;
                    let s: f64 = parts[1].parse().ok()?;
                    times.push(m * 60.0 + s);
                    rest = rest[end + 1..].trim_start();
                }
                _ => break,
            }
        }
        if times.is_empty() || rest.is_empty() {
            continue;
        }
        for t in times {
            out.push((t, rest.to_owned()));
        }
    }
    if out.is_empty() {
        None
    } else {
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        Some(out)
    }
}

/// Minimal query-value percent encoding (space becomes '+').
fn urlencode(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                o.push(b as char)
            }
            b' ' => o.push('+'),
            _ => o.push_str(&format!("%{b:02X}")),
        }
    }
    o
}
