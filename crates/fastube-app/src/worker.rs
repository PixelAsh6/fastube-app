//! Background worker: a tokio runtime on its own thread fed by a job queue,
//! answering with results over an mpsc channel. All network work (browse,
//! search, stream download + decode) happens here; the UI thread only drains.

use std::sync::mpsc::{Receiver, Sender};

use fastube_audio::StagedTrack;
use fastube_audio::decode::decode_bytes;
use fastube_ytm::Shelf;
use fastube_ytm::{
    AlbumPage, ArtistPage, BrowserAuth, Lyrics, SearchCard, SearchResult, Want, WebClient,
    account_info, album, artist, audio_stream, explore, fetch_lyrics, home, search, stream_bytes,
};

pub enum Job {
    Home,
    Explore,
    Album(String, String),
    Artist(String),
    Search(String),
    /// Load a track: stream URL, download, decode to mono f32. `serial`
    /// lets the UI drop results for clicks the user already skipped past.
    Play {
        card: SearchCard,
        serial: u64,
    },
    /// Radio / autoplay queue for a seed video, or for a mix playlist id
    /// (mix ids embed their seed video, so one of the two is always set).
    Radio {
        seed: Option<String>,
        playlist: Option<String>,
    },
    /// Warm the byte cache with the next queue entries.
    Prefetch(Vec<String>),
    /// Decode the next queue entry from the prefetch cache so the engine
    /// can stage it for a gapless handover. Cache miss = silent no-op.
    PreDecode(SearchCard),
    /// Account playlists for the sidebar (needs cookies).
    Library,
    /// Signed-in account name + avatar (title bar pfp, settings pane).
    Account,
    /// Rate a song like/dislike through the signed-in account.
    Rate {
        video: String,
        dislike: bool,
    },
    /// Synced lyrics for the current track (LRCLIB, free + keyless).
    Lyrics {
        artist: String,
        title: String,
    },
    /// Fetch + decode one art image; errors stay silent (tiles show).
    Image(String),
    /// Save a track to the downloads folder per the current settings.
    Download(SearchCard),
}

pub enum JobResult {
    Home(Vec<Shelf>),
    Explore(Vec<Shelf>),
    Album(AlbumPage),
    Artist(ArtistPage),
    Search(SearchResult),
    /// Decoded track ready for the engine.
    Loaded {
        card: SearchCard,
        staged: StagedTrack,
        serial: u64,
    },
    /// Radio queue entries for the current track.
    Queue(Vec<SearchCard>),
    /// The next queue entry, decoded and ready for StageNext.
    PreDecoded {
        card: SearchCard,
        staged: StagedTrack,
    },
    /// A finished download: file saved and indexed.
    Downloaded {
        card: SearchCard,
        path: String,
    },
    /// Sidebar playlists: (playlist_id, title, thumb_url), Liked songs first.
    Library(Vec<(String, String, String)>),
    /// The signed-in account identity.
    Account {
        name: String,
        thumb: Option<String>,
    },
    /// Lyrics for a track; None = nothing known to LRCLIB.
    Lyrics {
        key: String,
        lyrics: Option<Lyrics>,
    },
    /// Decoded artwork: rgba8 pixels ready for a texture.
    Art {
        url: String,
        width: usize,
        height: usize,
        rgba: Vec<u8>,
    },
    /// Artwork fetch or decode failed; the UI may retry a bounded number
    /// of times. Separate from Failed so it never triggers track skips.
    ArtFailed {
        url: String,
    },
    Failed(String),
}

/// How many queue entries the worker keeps pre-downloaded.
pub const PREFETCH_AHEAD: usize = 5;
/// Byte cache ceiling (~3.5MB per track; decoded PCM would need ~30MB each).
const CACHE_MAX_TRACKS: usize = PREFETCH_AHEAD + 2;

/// Live "station" entries loop a 30s window forever and cannot be played.
/// YouTube also leet-ifies the template word ("Kesha's $tation"), so the
/// match runs on a de-obfuscated title.
pub fn is_station_title(title: &str) -> bool {
    title.to_lowercase().replace('$', "s").contains("station")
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
    if let Some(ref path) = cookie_path
        && let Ok(auth) = BrowserAuth::from_file(path)
    {
        eprintln!("worker: cookies loaded");
        client.set_auth(auth);
    } else {
        eprintln!("worker: no cookies file, anonymous client");
    }
    // the vendored account client (library playlists, ratings, playlist
    // management) shares the same cookies
    let account = cookie_path
        .as_ref()
        .and_then(|p| BrowserAuth::from_file(p).ok())
        .and_then(|auth| {
            match fastube_ytm::YTMusicClient::builder()
                .with_browser_auth(auth)
                .build()
            {
                Ok(c) => Some(c),
                Err(e) => {
                    eprintln!("worker: account client unavailable: {e}");
                    None
                }
            }
        });

    // downloaded track bytes for the prefetch window (single-use: load_track
    // removes an entry when it consumes it), with each track's loudness
    let mut cache: std::collections::HashMap<String, (Vec<u8>, Option<f32>)> =
        std::collections::HashMap::new();
    let mut order: Vec<String> = Vec::new();

    while let Ok(job) = jobs_rx.recv() {
        eprintln!("worker: job in");
        // batch whatever is pending, then collapse the batch: a burst of
        // skips queues several Play jobs and only the newest click matters
        let mut batch = vec![job];
        while let Ok(next) = jobs_rx.try_recv() {
            batch.push(next);
        }
        if let Some(last_play) = batch.iter().rposition(|j| matches!(j, Job::Play { .. })) {
            batch = batch
                .into_iter()
                .enumerate()
                .filter(|(i, j)| *i == last_play || !matches!(j, Job::Play { .. }))
                .map(|(_, j)| j)
                .collect();
        }
        for job in batch {
            if let Some(r) = load_step(&client, &account, job, &mut cache, &mut order).await {
                let _ = results_tx.send(r);
            }
        }
    }
}

type TrackCache = std::collections::HashMap<String, (Vec<u8>, Option<f32>)>;

/// Execute one job; Prefetch answers with no result.
async fn load_step(
    client: &WebClient,
    account: &Option<fastube_ytm::YTMusicClient>,
    job: Job,
    cache: &mut TrackCache,
    order: &mut Vec<String>,
) -> Option<JobResult> {
    let result = match job {
        Job::Home => home(client)
            .await
            .map(|shelves: Vec<Shelf>| {
                eprintln!("worker: home ok, {} shelves", shelves.len());
                JobResult::Home(shelves)
            })
            .unwrap_or_else(|e| JobResult::Failed(format!("home: {e}"))),
        Job::Explore => explore(client)
            .await
            .map(|shelves: Vec<Shelf>| JobResult::Explore(shelves))
            .unwrap_or_else(|e| JobResult::Failed(format!("explore: {e}"))),
        Job::Artist(browse_id) => artist(client, &browse_id)
            .await
            .map(JobResult::Artist)
            .unwrap_or_else(|e| JobResult::Failed(format!("artist: {e}"))),
        Job::Album(browse_id, from) => album(client, &browse_id)
            .await
            .map(|mut p: AlbumPage| {
                if p.artist.is_empty() {
                    p.artist = from;
                }
                JobResult::Album(p)
            })
            .unwrap_or_else(|e| JobResult::Failed(format!("album: {e}"))),
        Job::Search(q) => search(client, &q)
            .await
            .map(|r: SearchResult| JobResult::Search(r))
            .unwrap_or_else(|e| JobResult::Failed(format!("search: {e}"))),
        Job::Play { card, serial } => load_track(client, card, cache, order, serial).await,
        Job::Radio { seed, playlist } => {
            let Some(video_id) = seed.clone() else {
                return Some(JobResult::Failed(
                    "mix has no seed video yet; open a song first".into(),
                ));
            };
            fastube_ytm::next(client, &video_id, playlist.as_deref())
                .await
                .map(|items: Vec<fastube_ytm::QueueItem>| {
                    // live "station" entries loop the same 30s window forever;
                    // they follow YT's "<name> Station" title template (sometimes
                    // leet-ified), and live entries carry duration "LIVE" or none.
                    // Songs only.
                    eprintln!("worker: radio ok, {} items", items.len());
                    JobResult::Queue(
                        items
                            .into_iter()
                            .filter(|i| {
                                !is_station_title(&i.title)
                                    && i.duration
                                        .as_deref()
                                        .is_some_and(|d| !d.eq_ignore_ascii_case("live"))
                            })
                            .map(|i| SearchCard {
                                title: i.title,
                                subtitle: i.author,
                                video_id: i.video_id,
                                playlist_id: i.playlist_id,
                                browse_id: None,
                                thumbnail: i.thumbnail,
                                aspect: None,
                                duration: i.duration,
                                artist_id: None,
                                album_id: None,
                            })
                            .filter(|c| c.video_id.is_some())
                            .collect(),
                    )
                })
                .unwrap_or_else(|e| JobResult::Failed(format!("radio: {e}")))
        }
        Job::Prefetch(ids) => {
            // fetch in parallel: each track takes seconds, and sequential
            // prefetches left gaps when the user skipped ahead early
            let client = std::sync::Arc::new(client.clone());
            let mut set = tokio::task::JoinSet::new();
            for video_id in ids {
                if cache.contains_key(&video_id) {
                    continue;
                }
                let client = std::sync::Arc::clone(&client);
                set.spawn(async move {
                    let res = download_track(&client, &video_id).await;
                    (video_id, res)
                });
            }
            while let Some(joined) = set.join_next().await {
                if let Ok((video_id, Ok((bytes, loudness_db)))) = joined {
                    order.push(video_id.clone());
                    cache.insert(video_id, (bytes, loudness_db));
                }
            }
            while order.len() > CACHE_MAX_TRACKS {
                let evict = order.remove(0);
                cache.remove(&evict);
            }
            return None;
        }
        Job::PreDecode(card) => {
            let video_id = card.video_id.clone()?;
            let Some((bytes, loudness_db)) = cache.remove(&video_id) else {
                eprintln!("worker: predecode miss for {video_id}");
                return None;
            };
            order.retain(|id| id != &video_id);
            let t = std::time::Instant::now();
            let decoded = match decode_bytes(bytes, "m4a") {
                Ok(d) => d,
                Err(e) => {
                    eprintln!("worker: predecode failed: {e}");
                    return None;
                }
            };
            let staged = StagedTrack::from_decoded(&decoded, loudness_db);
            eprintln!("worker: predecoded {} in {:?}", card.title, t.elapsed());
            return Some(JobResult::PreDecoded { card, staged });
        }
        Job::Library => match account {
            Some(a) => a
                .get_library_playlists(Some(25))
                .await
                .map(|list| {
                    JobResult::Library(
                        list.into_iter()
                            .map(|p| {
                                let thumb = p
                                    .thumbnails
                                    .last()
                                    .map(|t| t.url.clone())
                                    .unwrap_or_default();
                                (p.playlist_id, p.title, thumb)
                            })
                            .collect(),
                    )
                })
                .unwrap_or_else(|e| JobResult::Failed(format!("library: {e}"))),
            None => JobResult::Library(Vec::new()),
        },
        Job::Account => account_info(client)
            .await
            .map(|info| JobResult::Account {
                name: info.name,
                thumb: info.thumb,
            })
            .unwrap_or_else(|e| JobResult::Failed(format!("account: {e}"))),
        Job::Rate { video, dislike } => {
            // fire-and-forget: no result surface, failures stay in the log
            if let Some(a) = account {
                let status = if dislike {
                    fastube_ytm::LikeStatus::Dislike
                } else {
                    fastube_ytm::LikeStatus::Like
                };
                if let Err(e) = a.rate_song(&video, status).await {
                    eprintln!("worker: rate failed: {e}");
                }
            }
            return None;
        }
        Job::Lyrics { artist, title } => {
            let key = format!("{artist}|{title}");
            fetch_lyrics(client, &artist, &title)
                .await
                .map(|lyrics| JobResult::Lyrics { key, lyrics })
                .unwrap_or_else(|e| JobResult::Failed(format!("lyrics: {e}")))
        }
        Job::Image(url) => {
            // disk cache: the same cover never downloads twice
            let dir = art_cache_dir();
            let _ = std::fs::create_dir_all(&dir);
            let cache_path = dir.join(format!("{}.img", cache_key(&url)));
            let bytes = match std::fs::read(&cache_path) {
                Ok(b) => b,
                Err(_) => {
                    let fetched = match client.http().get(&url).send().await {
                        Ok(resp) => match resp.bytes().await {
                            Ok(b) => b.to_vec(),
                            Err(e) => {
                                eprintln!("worker: art fetch failed: {e}");
                                return Some(JobResult::ArtFailed { url });
                            }
                        },
                        Err(e) => {
                            eprintln!("worker: art fetch failed: {e}");
                            return Some(JobResult::ArtFailed { url });
                        }
                    };
                    let _ = std::fs::write(&cache_path, &fetched);
                    fetched
                }
            };
            match image::load_from_memory(&bytes) {
                Ok(img) => {
                    let rgba = img.to_rgba8();
                    let (width, height) = (rgba.width() as usize, rgba.height() as usize);
                    eprintln!("worker: art ok {}x{}", width, height);
                    return Some(JobResult::Art {
                        url,
                        width,
                        height,
                        rgba: rgba.into_raw(),
                    });
                }
                Err(e) => {
                    eprintln!("worker: art decode failed: {e}");
                    return Some(JobResult::ArtFailed { url });
                }
            }
        }
        Job::Download(card) => {
            let settings = fastube_core::Settings::load(&settings_path());
            let dir = settings.download_folder();
            eprintln!(
                "worker: downloading {} ({:?}) to {}",
                card.title,
                settings.download_format,
                dir.display()
            );
            match crate::downloads::download_card(client, &card, settings.download_format, &dir)
                .await
            {
                Ok(path) => {
                    let index_path = appdata_dir().join("downloads.json");
                    let mut entries = crate::downloads::load_index(&index_path);
                    if let Err(e) =
                        crate::downloads::index_track(&mut entries, &path, &card, &index_path)
                    {
                        eprintln!("worker: index write failed: {e}");
                    }
                    eprintln!("worker: downloaded to {}", path.display());
                    JobResult::Downloaded {
                        card,
                        path: path.display().to_string(),
                    }
                }
                Err(e) => JobResult::Failed(format!("download: {e}")),
            }
        }
    };
    Some(result)
}

/// %APPDATA%\fastube, created on demand.
pub fn appdata_dir() -> std::path::PathBuf {
    let dir = std::env::var("APPDATA")
        .map(|appdata| std::path::PathBuf::from(appdata).join("fastube"))
        .unwrap_or_else(|_| std::path::PathBuf::from(".fastube"));
    std::fs::create_dir_all(&dir).ok();
    dir
}

pub fn settings_path() -> std::path::PathBuf {
    appdata_dir().join("settings.json")
}

/// Album-art disk cache: fetched covers land here keyed by an fnv1a hash of
/// their url, so replays and the fullscreen hi-res variant cost no traffic.
pub fn art_cache_dir() -> std::path::PathBuf {
    appdata_dir().join("cache").join("art")
}

fn cache_key(url: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in url.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// Wipe the art cache (settings "Clear cache"); returns freed bytes.
pub fn clear_art_cache() -> u64 {
    let dir = art_cache_dir();
    let mut freed = 0u64;
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for e in entries.flatten() {
            if let Ok(md) = e.metadata() {
                freed += md.len();
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    freed
}

/// Stream URL -> byte payload (HLS segments or progressive download) plus
/// the track loudness for normalization. AAC only: the symphonia build has
/// no Opus decoder yet.
async fn download_track(
    client: &WebClient,
    video_id: &str,
) -> Result<(Vec<u8>, Option<f32>), String> {
    let stream = match audio_stream(client, video_id, Want::Aac).await {
        Ok(s) => s,
        Err(e) => {
            let msg = e.to_string();
            if msg.contains("LOGIN_REQUIRED") {
                return Err(format!(
                    "{msg} - sign-in needed: put a cookies.json in %APPDATA%\\fastube (see README), then restart"
                ));
            }
            return Err(format!("stream: {msg}"));
        }
    };
    eprintln!(
        "worker: stream itag={} opus={} live={} loudness={:?}",
        stream.itag, stream.opus, stream.is_live, stream.loudness_db
    );
    if stream.is_live {
        return Err("stations and live streams are not supported yet".into());
    }
    if stream.opus {
        return Err("only opus was offered for this track (opus decoding ships later)".into());
    }
    let bytes = stream_bytes(client, &stream)
        .await
        .map_err(|e| format!("download: {e}"))?;
    eprintln!("worker: downloaded {} bytes", bytes.len());
    Ok((bytes, stream.loudness_db))
}

/// Cached-or-download bytes, then decode -> mono staged track. Consumes a
/// cache hit so the prefetch window slides forward.
async fn load_track(
    client: &WebClient,
    card: SearchCard,
    cache: &mut TrackCache,
    order: &mut Vec<String>,
    serial: u64,
) -> JobResult {
    let Some(video_id) = card.video_id.clone() else {
        return JobResult::Failed("track has no video id".into());
    };
    let t = std::time::Instant::now();
    let cached = cache.remove(&video_id);
    if cached.is_some() {
        order.retain(|id| id != &video_id);
        eprintln!("worker: cache hit for {video_id}");
    }
    let (bytes, loudness_db) = match cached {
        Some((bytes, loudness_db)) => (bytes, loudness_db),
        None => {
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
            if stream.is_live {
                return JobResult::Failed("stations and live streams are not supported yet".into());
            }
            if stream.opus {
                return JobResult::Failed(
                    "only opus was offered for this track (opus decoding ships later)".into(),
                );
            }
            match stream_bytes(client, &stream).await {
                Ok(b) => {
                    eprintln!("worker: downloaded {} bytes in {:?}", b.len(), t.elapsed());
                    (b, stream.loudness_db)
                }
                Err(e) => return JobResult::Failed(format!("download: {e}")),
            }
        }
    };
    let decoded = match decode_bytes(bytes, "m4a") {
        Ok(d) => d,
        Err(e) => return JobResult::Failed(format!("decode: {e}")),
    };
    eprintln!("worker: decoded in {:?}", t.elapsed());
    let staged = StagedTrack::from_decoded(&decoded, loudness_db);
    JobResult::Loaded {
        card,
        staged,
        serial,
    }
}
