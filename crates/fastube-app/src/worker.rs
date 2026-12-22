//! Background worker: a tokio runtime on its own thread fed by a job queue,
//! answering with results over an mpsc channel. All network work (browse,
//! search, stream download + decode) happens here; the UI thread only drains.

use std::sync::mpsc::{Receiver, Sender};

use fastube_audio::StagedTrack;
use fastube_audio::decode::decode_bytes;
use fastube_ytm::Shelf;
use fastube_ytm::{
    AlbumPage, ArtistPage, BrowserAuth, SearchCard, SearchResult, Want, WebClient, album, artist,
    audio_stream, home, search, stream_bytes,
};

pub enum Job {
    Home,
    Album(String, String),
    Artist(String),
    Search(String),
    /// Load a track: stream URL, download, decode to mono f32.
    Play(SearchCard),
}

pub enum JobResult {
    Home(Vec<Shelf>),
    Album(AlbumPage),
    Artist(ArtistPage),
    Search(SearchResult),
    /// Decoded track ready for the engine.
    Loaded {
        card: SearchCard,
        staged: StagedTrack,
    },
    Failed(String),
}

pub struct Worker {
    pub jobs_tx: Sender<Job>,
    pub results_rx: Receiver<JobResult>,
}

/// Spawn the worker thread and its runtime.
pub fn spawn() -> Worker {
    let (jobs_tx, jobs_rx) = std::sync::mpsc::channel::<Job>();
    let (results_tx, results_rx) = std::sync::mpsc::channel::<JobResult>();
    std::thread::Builder::new()
        .name("fastube-worker".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .expect("worker runtime");
            rt.block_on(worker_loop(jobs_rx, results_tx));
        })
        .expect("spawn worker");
    Worker {
        jobs_tx,
        results_rx,
    }
}

async fn worker_loop(jobs_rx: Receiver<Job>, results_tx: Sender<JobResult>) {
    eprintln!("worker: connecting to YouTube Music...");
    let mut client = match WebClient::new_bootstrapped().await {
        Ok(c) => {
            eprintln!("worker: connected, visitor data acquired");
            c
        }
        Err(e) => {
            let _ = results_tx.send(JobResult::Failed(format!("connect failed: {e}")));
            // keep the loop alive so the UI can retry
            while jobs_rx.recv().is_ok() {
                let _ = results_tx.send(JobResult::Failed(
                    "not connected (bootstrapping failed); restart the app".into(),
                ));
            }
            return;
        }
    };
    // session cookies unlock streaming (bot check) and full-speed URLs
    let cookie_path = std::env::var("APPDATA")
        .ok()
        .map(|appdata| std::path::PathBuf::from(appdata).join("fastube/cookies.json"));
    if let Some(path) = cookie_path
        && let Ok(auth) = BrowserAuth::from_file(&path)
    {
        eprintln!("worker: cookies loaded");
        client.set_auth(auth);
    } else {
        eprintln!("worker: no cookies file, anonymous client");
    }

    while let Ok(job) = jobs_rx.recv() {
        eprintln!("worker: job in");
        let result = match job {
            Job::Home => home(&client)
                .await
                .map(|shelves: Vec<Shelf>| {
                    eprintln!("worker: home ok, {} shelves", shelves.len());
                    JobResult::Home(shelves)
                })
                .unwrap_or_else(|e| JobResult::Failed(format!("home: {e}"))),
            Job::Artist(browse_id) => artist(&client, &browse_id)
                .await
                .map(JobResult::Artist)
                .unwrap_or_else(|e| JobResult::Failed(format!("artist: {e}"))),
            Job::Album(browse_id, from) => album(&client, &browse_id)
                .await
                .map(|mut p: AlbumPage| {
                    if p.artist.is_empty() {
                        p.artist = from;
                    }
                    JobResult::Album(p)
                })
                .unwrap_or_else(|e| JobResult::Failed(format!("album: {e}"))),
            Job::Search(q) => search(&client, &q)
                .await
                .map(|r: SearchResult| JobResult::Search(r))
                .unwrap_or_else(|e| JobResult::Failed(format!("search: {e}"))),
            Job::Play(card) => load_track(&client, card).await,
        };
        let _ = results_tx.send(result);
    }
}

/// Stream URL -> download -> decode -> mono staged track. AAC first: the
/// symphonia build has no Opus decoder yet.
async fn load_track(client: &WebClient, card: SearchCard) -> JobResult {
    let Some(video_id) = card.video_id.clone() else {
        return JobResult::Failed("track has no video id".into());
    };
    let t = std::time::Instant::now();
    let stream = match audio_stream(client, &video_id, Want::Aac).await {
        Ok(s) => s,
        Err(e) => {
            let msg = e.to_string();
            if msg.contains("LOGIN_REQUIRED") {
                return JobResult::Failed(format!(
                    "{msg} - sign-in needed: put a cookies.json in %APPDATA%\\fastube (see README), then restart"
                ));
            }
            return JobResult::Failed(format!("stream: {msg}"));
        }
    };
    eprintln!(
        "worker: stream itag={} opus={} in {:?}",
        stream.itag,
        stream.opus,
        t.elapsed()
    );
    if stream.opus {
        return JobResult::Failed(
            "only opus was offered for this track (opus decoding ships later)".into(),
        );
    }
    let bytes = match stream_bytes(client, &stream).await {
        Ok(b) => b,
        Err(e) => return JobResult::Failed(format!("download: {e}")),
    };
    eprintln!("worker: downloaded {} bytes in {:?}", bytes.len(), t.elapsed());
    let decoded = match decode_bytes(bytes, "m4a") {
        Ok(d) => d,
        Err(e) => return JobResult::Failed(format!("decode: {e}")),
    };
    eprintln!("worker: decoded in {:?}", t.elapsed());
    let staged = StagedTrack::from_decoded(&decoded, stream.loudness_db);
    JobResult::Loaded { card, staged }
}
