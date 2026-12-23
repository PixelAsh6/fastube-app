//! The WEB_REMIX request layer used by the signed-in and browsing endpoints.
//! Streams use the visionOS client in [`crate::streams`] instead.

use serde_json::{Value, json};

use crate::auth::BrowserAuth;
use crate::context::{YTM_BASE_API, YTM_PARAMS_KEY, default_headers};
use crate::error::{Error, Result};

/// A client for the WEB_REMIX endpoints: search, browse, next, history and
/// library calls. Anonymous requests work for public content; library and
/// history need [`BrowserAuth`].
#[derive(Clone)]
pub struct WebClient {
    http: reqwest::Client,
    auth: Option<BrowserAuth>,
    visitor_data: String,
    language: String,
    location: String,
}

fn rand_alnum(n: usize) -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .subsec_nanos() as u64
        ^ (std::process::id() as u64) << 20;
    let mut state = seed | 1;
    let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    (0..n)
        .map(|_| {
            // xorshift64
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            alphabet[(state % alphabet.len() as u64) as usize] as char
        })
        .collect()
}

/// A plausible visitorData value. YouTube accepts arbitrary opaque strings
/// here and echoes one back in responses; a stable per-install value keeps
/// recommendations consistent. The app persists it; tests regenerate.
fn generate_visitor_data() -> String {
    use base64::Engine;
    let raw = rand_alnum(24);
    let encoded = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(raw.as_bytes());
    format!("Cgt{}%3D%3D", encoded)
}

impl WebClient {
    /// Anonymous client for public content.
    pub fn new() -> Result<Self> {
        Self::build(None)
    }

    /// Anonymous client whose visitorData is scraped from the real
    /// music.youtube.com homepage. YouTube serves fuller responses to a
    /// visitor id it issued itself; fall back to a generated one offline.
    pub async fn new_bootstrapped() -> Result<Self> {
        let mut client = Self::build(None)?;
        const HOME: &str = "https://music.youtube.com/";
        let ua = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
        let body = client
            .http
            .get(HOME)
            .header("user-agent", ua)
            .header("accept-language", "en-US,en;q=0.9")
            .timeout(std::time::Duration::from_secs(12))
            .send()
            .await;
        let visitor = match body {
            Ok(resp) => resp.text().await.ok().and_then(|text| {
                text.split("\"visitorData\":\"")
                    .nth(1)
                    .and_then(|rest| rest.split('"').next())
                    .map(str::to_owned)
            }),
            Err(_) => None,
        };
        if let Some(vd) = visitor {
            client.visitor_data = vd;
        }
        Ok(client)
    }

    /// Client signed in with browser cookies (library, history, rating).
    pub fn with_auth(auth: BrowserAuth) -> Result<Self> {
        Self::build(Some(auth))
    }

    fn build(auth: Option<BrowserAuth>) -> Result<Self> {
        // No total timeout: the same client downloads multi-megabyte streams.
        // read_timeout still fails fast on a stalled connection, and API
        // calls set their own per-request timeouts where they want one.
        let http = reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(10))
            .read_timeout(std::time::Duration::from_secs(30))
            .build()
            .map_err(Error::Http)?;
        Ok(Self {
            http,
            auth,
            visitor_data: generate_visitor_data(),
            language: "en".to_string(),
            location: "US".to_string(),
        })
    }

    pub fn visitor_data(&self) -> &str {
        &self.visitor_data
    }

    /// The shared HTTP client, for endpoints built outside `post`.
    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    /// Attach or replace browser auth (cookies + SAPISIDHASH) on this client.
    pub fn set_auth(&mut self, auth: BrowserAuth) {
        self.auth = Some(auth);
    }

    pub fn auth(&self) -> Option<&BrowserAuth> {
        self.auth.as_ref()
    }

    /// Fail when an endpoint needs cookies and none are configured.
    pub fn require_auth(&self) -> Result<&BrowserAuth> {
        self.auth.as_ref().ok_or(Error::AuthRequired)
    }

    fn context(&self) -> Value {
        let client_version = format!("1.{}.01.00", chrono::Utc::now().format("%Y%m%d"));
        json!({
            "context": {
                "client": {
                    "clientName": "WEB_REMIX",
                    "clientVersion": client_version,
                    "hl": self.language,
                    "gl": self.location,
                    "visitorData": self.visitor_data,
                },
                "user": {},
            }
        })
    }

    /// POST to an InnerTube endpoint, adding the WEB_REMIX context and the
    /// browser headers (cookies + SAPISIDHASH) when signed in.
    pub async fn post(&self, endpoint: &str, mut body: Value) -> Result<Value> {
        let context = self.context();
        for (k, v) in context["context"].as_object().into_iter().flatten() {
            body["context"][k] = v.clone();
        }
        // endpoints may carry a fragment (music#getSearchSuggestions); it has
        // to sit after the query string or the URL breaks
        let (path, fragment) = match endpoint.split_once('#') {
            Some((p, f)) => (p, Some(f)),
            None => (endpoint, None),
        };
        let mut url = format!("{YTM_BASE_API}{path}?alt=json{YTM_PARAMS_KEY}");
        if let Some(f) = fragment {
            url.push('#');
            url.push_str(f);
        }
        let mut req = self.http.post(&url);
        for (name, value) in default_headers() {
            req = req.header(name, value);
        }
        if let Some(auth) = &self.auth {
            req = req
                .header("authorization", auth.get_authorization()?)
                .header("cookie", &auth.cookie)
                .header("x-goog-authuser", &auth.x_goog_authuser)
                .header("x-origin", &auth.origin);
        }
        let resp = req.json(&body).send().await.map_err(Error::Http)?;
        let status = resp.status();
        let value: Value = resp.json().await.map_err(Error::Http)?;
        if !status.is_success() {
            return Err(Error::Server {
                status: status.as_u16(),
                message: value["error"]["message"]
                    .as_str()
                    .unwrap_or("request failed")
                    .to_string(),
            });
        }
        Ok(value)
    }
}
