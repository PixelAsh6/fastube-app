//! FasTUBE Windows shell: browse mode per the approved v2.5 design (toprow,
//! sidebar, card shelves, player bar with top-edge progress, queue drawer).
//! Live data from fastube-ytm, real playback through fastube-audio.

use std::sync::mpsc::TryRecvError;
use std::time::Duration;

use eframe::egui;
use fastube_app::{smtc, worker};
use fastube_audio::{AudioCmd, AudioEngine, AudioEvent};
use fastube_ytm::{AlbumPage, Lyrics, SearchCard, SearchResult, Shelf, ShelfKind};
use raw_window_handle::HasWindowHandle;
use worker::{Job, JobResult, Worker};

// design tokens (mock v2.5, dark theme)
// palette aligned with the Aeri (ytm-rs) reference: warm purple-tinted darks,
// brighter dim text, YT-red accent
const BG: egui::Color32 = egui::Color32::from_rgb(0x0c, 0x0a, 0x0e);
const PANEL: egui::Color32 = egui::Color32::from_rgb(0x14, 0x10, 0x1a);
const PANEL2: egui::Color32 = egui::Color32::from_rgb(0x1c, 0x18, 0x20);
const FG: egui::Color32 = egui::Color32::from_rgb(0xf2, 0xf0, 0xf5);
const DIM: egui::Color32 = egui::Color32::from_rgb(0xb2, 0xac, 0xba);
const ACCENT: egui::Color32 = egui::Color32::from_rgb(0xff, 0x30, 0x48);
/// Brand purple: the idle gradient tint when no track is playing and the
/// user picked no accent swatch.
const IDLE_TINT: egui::Color32 = egui::Color32::from_rgb(0x9d, 0x4d, 0xf0);

fn line() -> egui::Color32 {
    egui::Color32::from_white_alpha(23)
}

#[derive(Clone)]
enum Page {
    Home(Vec<Shelf>),
    Explore(Vec<Shelf>),
    Library,
    Album(AlbumPage),
    Artist(fastube_ytm::ArtistPage),
    Search(SearchResult),
}

/// Songs of the current view: the queue context next/prev walk.
struct NowPlaying {
    card: SearchCard,
    duration: Duration,
}

struct FasTubeApp {
    worker: Worker,
    audio: Option<AudioEngine>,
    page: Option<Page>,
    back: Vec<Page>,
    forward: Vec<Page>,
    context: Vec<SearchCard>,
    queue: Vec<SearchCard>,
    history: Vec<SearchCard>,
    /// Set when a radio fetch was sent to refill the queue after the
    /// current track; the Queue result then starts the next track.
    radio_pending: bool,
    /// Context passed by a page click; consumed by start_current to rebuild
    /// the queue. Queue/radio/skip plays keep the existing queue.
    pending_context: Option<Vec<SearchCard>>,
    /// The play request came from queue auto-advance: a failed load should
    /// try the next entry instead of stalling.
    auto_advance: bool,
    /// Consecutive auto-advance failures; a long streak stops the radio.
    failed_streak: u32,
    /// Radio chains in when the queue runs dry (settings.radio_autoplay).
    radio_autoplay: bool,
    /// Settings toggle: keep the player bar while nothing plays.
    show_idle_player_bar: bool,
    /// Shuffle the remaining queue (scrambled once on enable).
    shuffle: bool,
    /// Repeat mode: off, whole queue, or the current track.
    repeat: fastube_core::queue::Repeat,
    /// Dominant color per art url, sampled when the texture arrives.
    art_colors: std::collections::HashMap<String, egui::Color32>,
    /// Accent sampled from the current track's art; drives the gradients.
    primary: Option<egui::Color32>,
    /// Expanded sidebar width (collapse/expand keeps it; resize clamps it).
    expanded_width: f32,
    /// Settings popup (account button) open.
    settings_open: bool,
    /// Per-shelf carousel scroll position (index of the first visible item).
    carousel: std::collections::HashMap<u64, usize>,
    /// Album/playlist page sort: 0 server order, 1 title, 2 duration.
    sort_mode: u8,
    /// "Find in this list" filter text on playlist pages.
    find: String,
    /// Lyrics sidepanel open (exclusive with the queue panel).
    lyrics_open: bool,
    /// Panel expand animation progress 0..1 (queue / lyrics).
    panel_anim: f32,
    /// Animated sidebar width in px.
    sidebar_anim: f32,
    /// Which settings dialog pane is showing.
    settings_pane: u8,
    /// Queue overlay width while dragging (persisted on release).
    queue_drag_width: f32,
    /// User-chosen accent tint (hex); None = brand purple when idle.
    accent_tint: Option<String>,
    /// Video ids the radio added; the queue drawer marks them so the user
    /// sees which entries were not picked by hand.
    radio_ids: std::collections::HashSet<String>,
    /// Seek target shown on the bar until the engine lands there (the
    /// position readout lags the command by a few frames).
    seek_target: Option<Duration>,
    /// Account playlists for the sidebar (id, title, thumb), fetched once.
    library: Vec<(String, String, String)>,
    /// Last executed search, for the reload button.
    last_query: String,
    /// Last opened artist channel, for reload.
    last_artist: Option<String>,
    /// Search pill text field has focus (pill styling reacts to it).
    search_focused: bool,
    /// Album art textures by url (worker fetches, app uploads to GPU).
    textures: std::collections::HashMap<String, egui::TextureHandle>,
    /// Art urls already requested from the worker.
    art_requested: std::collections::HashSet<String>,
    /// Art fetch failure counts per url; after 3 tries the tile stays tint.
    art_attempts: std::collections::HashMap<String, u8>,
    /// Next track staged into the engine for gapless handover; promoted
    /// to `current` on the engine's end-of-track events.
    pending_staged: Option<(SearchCard, Duration)>,
    /// Signed-in identity: display name + avatar url, from the account menu.
    account: Option<(String, Option<String>)>,
    /// The primary color the gradient currently shows; eases toward the
    /// track's art color so song changes don't snap the whole window.
    display_primary: Option<egui::Color32>,
    /// Real lyrics for the current track (LRCLIB); None = pending/not found.
    lyrics: Option<Lyrics>,
    /// Which track the lyrics answer belongs to ("artist|title").
    lyrics_for: Option<String>,
    /// Window was maximized before entering fullscreen; restored on exit.
    fs_was_maximized: bool,
    /// Applied the frame AFTER fullscreen exit (same-batch maximize is
    /// swallowed by the fullscreen teardown).
    restore_maximize: bool,
    /// Right-click song menu: the card + the opening pointer position.
    ctx_menu: Option<(SearchCard, egui::Pos2)>,
    current: Option<NowPlaying>,
    playing: bool,
    volume: f32,
    search: String,
    collapsed: bool,
    queue_open: bool,
    /// Which panel the running open/close animation belongs to
    /// (0 none, 1 queue, 2 lyrics) - the fade-out must not swap panels.
    panel_last: u8,
    fullscreen: bool,
    status: String,
    /// Bumped per play request; results with older serials are stale skips.
    play_serial: u64,
    smtc: Option<smtc::Smtc>,
    tick: std::cell::Cell<u64>,
}

impl FasTubeApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = &cc.egui_ctx;
        set_style(ctx);
        let settings = fastube_core::Settings::load(&worker::settings_path());
        let volume = settings.volume.clamp(0.0, 1.0);
        let worker = worker::spawn();
        let _ = worker.jobs_tx.send(Job::Home);
        let _ = worker.jobs_tx.send(Job::Library);
        let _ = worker.jobs_tx.send(Job::Account);
        let audio = match AudioEngine::new() {
            Ok(a) => {
                a.send(AudioCmd::Volume(volume));
                a.send(AudioCmd::Crossfade(fastube_audio::Crossfade {
                    style: fastube_audio::CrossfadeStyle::Smooth,
                    // crossfade disabled for now: the staging race behind it
                    // produced stuck-at-zero tracks; revisit with the engine
                    duration: Duration::from_secs(0),
                }));
                a.send(AudioCmd::Normalize(settings.normalize));
                Some(a)
            }
            Err(e) => {
                eprintln!("audio device unavailable: {e}");
                None
            }
        };
        FasTubeApp {
            worker,
            audio,
            page: None,
            back: Vec::new(),
            forward: Vec::new(),
            context: Vec::new(),
            queue: Vec::new(),
            history: Vec::new(),
            radio_pending: false,
            pending_context: None,
            auto_advance: false,
            failed_streak: 0,
            radio_autoplay: settings.radio_autoplay,
            show_idle_player_bar: settings.show_idle_player_bar,
            shuffle: false,
            repeat: fastube_core::queue::Repeat::Off,
            art_colors: Default::default(),
            primary: None,
            expanded_width: settings.sidebar_width.unwrap_or(236.0).clamp(180.0, 420.0),
            settings_open: false,
            carousel: Default::default(),
            sort_mode: 0,
            find: String::new(),
            lyrics_open: false,
            panel_anim: 0.0,
            sidebar_anim: settings.sidebar_width.unwrap_or(236.0).clamp(180.0, 420.0),
            settings_pane: 1,
            queue_drag_width: settings.queue_width.unwrap_or(300.0).clamp(240.0, 440.0),
            accent_tint: settings.accent_tint.clone(),
            radio_ids: Default::default(),
            seek_target: None,
            library: Vec::new(),
            last_query: String::new(),
            last_artist: None,
            search_focused: false,
            textures: Default::default(),
            art_requested: Default::default(),
            art_attempts: Default::default(),
            pending_staged: None,
            account: None,
            display_primary: None,
            lyrics: None,
            lyrics_for: None,
            fs_was_maximized: false,
            restore_maximize: false,
            ctx_menu: None,
            current: None,
            playing: false,
            volume,
            search: String::new(),
            collapsed: false,
            queue_open: false,
            panel_last: 0,
            fullscreen: false,
            status: String::new(),
            play_serial: 0,
            smtc: None,
            tick: std::cell::Cell::new(0),
        }
    }

    fn push_page(&mut self, page: Page) {
        if let Some(p) = self.page.take() {
            self.back.push(p);
        }
        self.forward.clear();
        self.page = Some(page);
    }

    fn go_back(&mut self) {
        if let Some(p) = self.back.pop() {
            if let Some(cur) = self.page.take() {
                self.forward.push(cur);
            }
            self.page = Some(p);
        }
    }

    fn go_forward(&mut self) {
        if let Some(p) = self.forward.pop() {
            if let Some(cur) = self.page.take() {
                self.back.push(cur);
            }
            self.page = Some(p);
        }
    }

    fn play_card(&mut self, card: &SearchCard, context: Vec<SearchCard>) {
        if card.video_id.is_none() {
            self.status = "this row has no playable stream".into();
            return;
        }
        self.pending_context = if context.is_empty() {
            None
        } else {
            self.context = context;
            Some(self.context.clone())
        };
        self.radio_pending = false;
        self.auto_advance = false;
        self.pending_staged = None;
        self.play_serial += 1;
        let _ = self.worker.jobs_tx.send(Job::Play {
            card: card.clone(),
            serial: self.play_serial,
        });
    }

    fn start_current(&mut self, card: SearchCard, staged: fastube_audio::StagedTrack) {
        let duration = staged.duration;
        self.failed_streak = 0;
        self.seek_target = None;
        if let Some(context) = self.pending_context.take() {
            // queue: the rest of the clicked view's songs after this one
            let pos = context
                .iter()
                .position(|c| c.video_id == card.video_id)
                .unwrap_or(0);
            self.queue = context[pos + 1..]
                .iter()
                .filter(|c| c.video_id.is_some() && !worker::is_station_title(&c.title))
                .cloned()
                .collect();
            eprintln!(
                "ui: queue rebuilt from context, {} entries: {:?}",
                self.queue.len(),
                self.queue.iter().map(|c| &c.title).collect::<Vec<_>>()
            );
        }
        self.send_prefetch();
        // decode the next entry ahead of time so the engine can stage it
        // for a gapless handover
        if let Some(next) = self.queue.first().cloned() {
            let _ = self.worker.jobs_tx.send(Job::PreDecode(next));
        }
        if let Some(prev) = self.current.take() {
            self.push_history(prev.card);
        }
        if let Some(audio) = &self.audio {
            audio.send(AudioCmd::Play(staged));
        }
        self.primary = card
            .thumbnail
            .as_deref()
            .and_then(|u| self.art_colors.get(&color_key(u)).copied());
        self.current = Some(NowPlaying { card, duration });
        self.request_lyrics();
        self.playing = true;
        self.status.clear();
    }

    /// Ask the worker for the current track's lyrics (LRCLIB). Keyed so a
    /// late answer for a skipped track never lands.
    fn request_lyrics(&mut self) {
        let Some(n) = &self.current else {
            return;
        };
        let artist = n
            .card
            .subtitle
            .split(" · ")
            .next()
            .unwrap_or_default()
            .to_string();
        let key = format!("{artist}|{}", n.card.title);
        if self.lyrics_for.as_deref() != Some(key.as_str()) {
            self.lyrics_for = Some(key.clone());
            self.lyrics = None;
            let _ = self.worker.jobs_tx.send(Job::Lyrics {
                artist,
                title: n.card.title.clone(),
            });
        }
    }

    /// Keep the prefetch window (next queue entries) downloaded in the
    /// worker's byte cache so plays start without a download step.
    fn send_prefetch(&mut self) {
        let ids: Vec<String> = self
            .queue
            .iter()
            .take(worker::PREFETCH_AHEAD)
            .filter_map(|c| c.video_id.clone())
            .collect();
        if !ids.is_empty() {
            let _ = self.worker.jobs_tx.send(Job::Prefetch(ids));
        }
    }

    /// Play the next queue entry; fetch radio when the queue ran dry.
    fn next_track(&mut self) {
        let next = self.queue.first().cloned();
        match next {
            Some(card) => {
                self.queue.remove(0);
                self.play_card(&card, Vec::new());
                self.auto_advance = true;
                self.send_prefetch();
            }
            None => {
                let current_id = self.current.as_ref().and_then(|n| n.card.video_id.clone());
                // repeat-all rebuilds the queue from the original context
                // before falling back to the radio
                if self.repeat == fastube_core::queue::Repeat::All && !self.context.is_empty() {
                    let ctx = self.context.clone();
                    self.queue = ctx
                        .into_iter()
                        .filter(|c| {
                            c.video_id.is_some()
                                && c.video_id != current_id
                                && !worker::is_station_title(&c.title)
                        })
                        .collect();
                    if !self.queue.is_empty() {
                        if self.shuffle {
                            self.toggle_scramble();
                        }
                        let card = self.queue.remove(0);
                        self.play_card(&card, Vec::new());
                        self.auto_advance = true;
                        self.send_prefetch();
                        return;
                    }
                }
                let Some(video_id) = current_id else {
                    self.playing = false;
                    return;
                };
                if !self.radio_autoplay {
                    self.playing = false;
                    return;
                }
                if !self.radio_pending {
                    self.radio_pending = true;
                    let _ = self.worker.jobs_tx.send(Job::Radio {
                        seed: Some(video_id),
                        playlist: None,
                    });
                }
            }
        }
    }

    fn skip(&mut self, delta: isize) {
        if delta > 0 {
            // a staged handover may already be fading in; drop it from the
            // queue so it is not replayed after the skip
            if self.pending_staged.take().is_some() {
                self.queue.remove(0);
            }
            self.next_track();
        } else if let Some(prev) = self.history.pop() {
            self.play_card(&prev, Vec::new());
        }
    }

    /// Skip to a queued entry: it becomes the current song, everything
    /// after it stays queued, everything before it is dropped.
    fn jump_to(&mut self, idx: usize) {
        let Some(card) = self.queue.get(idx).cloned() else {
            return;
        };
        self.queue.drain(0..=idx);
        self.radio_pending = false;
        self.play_card(&card, Vec::new());
        self.auto_advance = true;
        self.send_prefetch();
    }

    /// Toggle shuffle: on scrambles the remaining queue once, off restores
    /// the original context order (minus the current track and stations).
    fn toggle_shuffle(&mut self) {
        self.shuffle = !self.shuffle;
        if self.shuffle {
            self.toggle_scramble();
        } else if !self.context.is_empty() {
            let cur = self.current.as_ref().and_then(|n| n.card.video_id.clone());
            self.queue = self
                .context
                .iter()
                .filter(|c| {
                    c.video_id.is_some() && c.video_id != cur && !worker::is_station_title(&c.title)
                })
                .cloned()
                .collect();
            self.send_prefetch();
        }
    }

    /// Fisher-Yates the remaining queue in place.
    fn toggle_scramble(&mut self) {
        // xorshift64* seeded from the clock; a full crate for a queue
        // shuffle is overkill
        let mut state = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos() as u64 ^ (d.as_secs() << 20))
            .unwrap_or(0x9E3779B97F4A7C15)
            | 1;
        for i in (1..self.queue.len()).rev() {
            state ^= state >> 12;
            state ^= state << 25;
            state ^= state >> 27;
            let j = ((state.wrapping_mul(0x2545F4914F6CDD1D)) >> 33) as usize % (i + 1);
            self.queue.swap(i, j);
        }
    }

    /// Cycle repeat Off -> All -> One -> Off.
    fn cycle_repeat(&mut self) {
        self.repeat = match self.repeat {
            fastube_core::queue::Repeat::Off => fastube_core::queue::Repeat::All,
            fastube_core::queue::Repeat::All => fastube_core::queue::Repeat::One,
            fastube_core::queue::Repeat::One => fastube_core::queue::Repeat::Off,
        };
    }

    fn drain_worker(&mut self, ctx: &egui::Context) {
        loop {
            match self.worker.results_rx.try_recv() {
                Ok(JobResult::Home(shelves)) => {
                    eprintln!("ui: home result in, {} shelves", shelves.len());
                    self.push_page(Page::Home(shelves));
                    self.status.clear();
                }
                Ok(JobResult::Explore(shelves)) => {
                    self.push_page(Page::Explore(shelves));
                    self.status.clear();
                }
                Ok(JobResult::Album(page)) => {
                    self.push_page(Page::Album(page));
                    self.status.clear();
                }
                Ok(JobResult::Artist(page)) => {
                    self.push_page(Page::Artist(page));
                    self.status.clear();
                }
                Ok(JobResult::Search(result)) => {
                    self.push_page(Page::Search(result));
                    self.status.clear();
                }
                Ok(JobResult::Loaded {
                    card,
                    staged,
                    serial,
                }) => {
                    if serial == self.play_serial {
                        self.start_current(card, staged);
                    }
                    // stale serial: the user already skipped past this click
                }
                Ok(JobResult::PreDecoded { card, staged }) => {
                    // stage for the engine's gapless handover; promoted to
                    // current when the engine reports the old track done
                    let dur = staged.duration;
                    if let Some(audio) = &self.audio {
                        audio.send(AudioCmd::StageNext(staged));
                        self.pending_staged = Some((card, dur));
                    }
                }
                Ok(JobResult::Library(list)) => {
                    self.library = list;
                }
                Ok(JobResult::Account { name, thumb }) => {
                    self.account = Some((name, thumb));
                }
                Ok(JobResult::Lyrics { key, lyrics }) => {
                    // a skipped track's late answer never lands
                    if self.lyrics_for.as_deref() == Some(key.as_str()) {
                        self.lyrics = lyrics;
                    }
                }
                Ok(JobResult::Art {
                    url,
                    width,
                    height,
                    rgba,
                }) => {
                    let image = egui::ColorImage::from_rgba_unmultiplied(
                        [width.max(1), height.max(1)],
                        &rgba,
                    );
                    let handle = ctx.load_texture(format!("art:{url}"), image, Default::default());
                    self.textures.insert(url.clone(), handle);
                    // colors key on the size-agnostic prefix so a hi-res
                    // variant and the original resolve to the same tint
                    let ck = color_key(&url);
                    let color = dominant_color(&rgba);
                    self.art_colors.insert(ck.clone(), color);
                    if let Some(n) = &self.current
                        && color_key(n.card.thumbnail.as_deref().unwrap_or("")) == ck
                    {
                        self.primary = Some(color);
                    }
                }
                Ok(JobResult::ArtFailed { url }) => {
                    // retry a bounded number of times, then leave the tint
                    // tile in place (transient network hiccups recover,
                    // dead urls stop burning requests). The url stays in
                    // art_requested throughout so render never re-fires.
                    let tries = self.art_attempts.entry(url.clone()).or_insert(0);
                    if *tries < 3 {
                        *tries += 1;
                        let _ = self.worker.jobs_tx.send(Job::Image(url));
                    }
                }
                Ok(JobResult::Queue(items)) => {
                    self.radio_pending = false;
                    // a station/loop-back radio answer must not repeat the
                    // current video; if nothing new came back, stop cleanly
                    let cur = self.current.as_ref().and_then(|n| n.card.video_id.clone());
                    let fresh: Vec<SearchCard> = items
                        .into_iter()
                        .filter(|c| c.video_id.is_some() && c.video_id != cur)
                        .collect();
                    eprintln!(
                        "ui: radio queue +{} entries: {:?}",
                        fresh.len(),
                        fresh.iter().map(|c| &c.title).collect::<Vec<_>>()
                    );
                    if fresh.is_empty() {
                        self.playing = false;
                        self.status.clear();
                    } else {
                        for c in &fresh {
                            if let Some(id) = &c.video_id {
                                self.radio_ids.insert(id.clone());
                            }
                        }
                        self.queue.extend(fresh);
                        self.send_prefetch();
                        self.next_track();
                    }
                }
                Ok(JobResult::Downloaded { card: _, path }) => {
                    self.status = format!("saved {}", path);
                }
                Ok(JobResult::Failed(e)) => {
                    self.radio_pending = false;
                    // auto-advance loads may hit unplayable entries (country
                    // blocks, stations); skip forward unless it keeps failing
                    if self.auto_advance && self.failed_streak < 3 && self.current.is_some() {
                        self.failed_streak += 1;
                        eprintln!("ui: skipping unplayable queue entry: {e}");
                        self.next_track();
                    } else {
                        self.auto_advance = false;
                        self.status = e;
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    eprintln!("ui: worker channel disconnected");
                    self.status = "worker stopped".into();
                    break;
                }
            }
        }
    }

    fn drain_audio_events(&mut self) {
        let Some(audio) = &self.audio else { return };
        for ev in audio.poll_events() {
            match ev {
                // natural end with nothing staged: advance; a staged
                // handover promotes instead (crossfade sends TrackStarted,
                // plain handover sends TrackEnded)
                AudioEvent::TrackEnded => self.on_track_finished(),
                AudioEvent::Paused => self.playing = false,
                // promotion of a staged track (crossfade path); must NOT
                // advance the queue again afterwards
                AudioEvent::TrackStarted => {
                    self.playing = true;
                    self.promote_staged();
                }
                AudioEvent::Resumed => self.playing = true,
                _ => {}
            }
        }
    }

    /// Promote the staged next track to current, keeping the played one in
    /// history. Returns false when nothing was staged.
    fn promote_staged(&mut self) -> bool {
        let Some((card, duration)) = self.pending_staged.take() else {
            return false;
        };
        self.seek_target = None;
        // the staged entry sits at the front of the queue; drop it so the
        // next walk does not replay the promoted track
        if self.queue.first().and_then(|c| c.video_id.as_ref()) == card.video_id.as_ref() {
            self.queue.remove(0);
            if let Some(id) = &card.video_id {
                self.radio_ids.remove(id);
            }
        }
        if let Some(prev) = self.current.take() {
            self.push_history(prev.card);
        }
        self.primary = card
            .thumbnail
            .as_deref()
            .and_then(|u| self.art_colors.get(&color_key(u)).copied());
        self.current = Some(NowPlaying { card, duration });
        self.request_lyrics();
        self.send_prefetch();
        if let Some(next) = self.queue.first().cloned() {
            let _ = self.worker.jobs_tx.send(Job::PreDecode(next));
        }
        true
    }

    /// The engine finished the current track with nothing staged.
    fn on_track_finished(&mut self) {
        if self.promote_staged() {
            return;
        }
        // repeat-one replays the current track without touching the queue
        if self.repeat == fastube_core::queue::Repeat::One
            && let Some(card) = self.current.as_ref().map(|n| n.card.clone())
        {
            self.play_card(&card, Vec::new());
            self.auto_advance = true;
            return;
        }
        if self.queue.is_empty() && !self.radio_autoplay {
            self.playing = false;
            return;
        }
        self.next_track();
    }

    /// History push with same-song dedupe: rapid re-plays of one track
    /// (serial drops, retry loads) must not fill the list.
    fn push_history(&mut self, card: SearchCard) {
        if self.history.last().and_then(|c| c.video_id.as_ref()) != card.video_id.as_ref() {
            self.history.push(card);
        }
    }

    /// Paint album art for `url` inside `rect`; uploads and caches textures
    /// on demand (the tinted tile below stays visible while fetching).
    /// UVs are normalized 0..1 with a center crop so any source aspect
    /// fills the rect without distortion.
    /// Paint album art for `url` inside `rect`; uploads and caches textures
    /// on demand (the tinted tile below stays visible while fetching).
    /// UVs are normalized 0..1 with a center crop so any source aspect
    /// fills the rect, corners are iOS-style squircles.
    fn art(&mut self, ui: &mut egui::Ui, rect: egui::Rect, url: Option<&str>, _radius: u8) {
        self.art_rounded(ui, rect, url, squircle_radius(rect));
    }

    /// Same lazy fetch + center-crop, but cropped to a full circle (the
    /// account avatar in the title strip).
    fn art_circle(&mut self, ui: &mut egui::Ui, rect: egui::Rect, url: Option<&str>) {
        self.art_rounded(
            ui,
            rect,
            url,
            (rect.width() * 0.5).min(u8::MAX as f32) as u8,
        );
    }

    fn art_rounded(&mut self, ui: &mut egui::Ui, rect: egui::Rect, url: Option<&str>, radius: u8) {
        let Some(url) = url else {
            return;
        };
        // large surfaces need the hi-res variant or they pixelate
        let url = if rect.width().max(rect.height()) > 380.0 {
            hi_res_url(url)
        } else {
            url.to_owned()
        };
        if let Some(handle) = self.textures.get(&url) {
            let tsz = handle.resolution_vec2();
            let tex_aspect = tsz.x / tsz.y.max(1.0);
            let rect_aspect = rect.width() / rect.height().max(1.0);
            let uv = if tex_aspect > rect_aspect {
                let u = rect_aspect / tex_aspect;
                egui::Rect::from_min_size(egui::pos2((1.0 - u) * 0.5, 0.0), egui::vec2(u, 1.0))
            } else {
                let v = tex_aspect / rect_aspect;
                egui::Rect::from_min_size(egui::pos2(0.0, (1.0 - v) * 0.5), egui::vec2(1.0, v))
            };
            let img = egui::Image::new(egui::ImageSource::Texture((handle.id(), tsz).into()))
                .uv(uv)
                // stretch the uv crop to the exact rect; the crop above
                // already preserves the source aspect, egui's own aspect
                // fitting would letterbox the tile
                .maintain_aspect_ratio(false)
                .fit_to_exact_size(rect.size())
                .corner_radius(radius);
            ui.put(rect, img);
        } else if self.art_requested.insert(url.to_owned()) {
            let _ = self.worker.jobs_tx.send(Job::Image(url.to_owned()));
        }
    }
}

impl eframe::App for FasTubeApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.tick.set(self.tick.get() + 1);
        if self.tick.get().is_multiple_of(120) {
            eprintln!(
                "ui: frame {} page={} status={:?}",
                self.tick.get(),
                self.page.is_some(),
                self.status
            );
        }
        self.drain_worker(&ctx);
        self.drain_audio_events();

        // SMTC: create once the window handle exists, then mirror state
        if self.smtc.is_none()
            && let Some(window) = frame.winit_window()
            && let Ok(handle) = window.window_handle()
            && let raw_window_handle::RawWindowHandle::Win32(w) = handle.as_raw()
        {
            match smtc::Smtc::create(w.hwnd.get()) {
                Ok(s) => self.smtc = Some(s),
                Err(e) => eprintln!("smtc: unavailable: {e}"),
            }
        }
        while let Some(s) = self.smtc.as_mut() {
            match s.actions.try_recv() {
                Ok(a) => smtc_action(self, a),
                Err(_) => break,
            }
        }
        if let (Some(s), Some(np)) = (self.smtc.as_mut(), self.current.as_ref()) {
            // shelf subtitles join "artist · N plays · album" (home/search)
            // while playlist rows read "Song · artist"; take the piece that
            // is neither a play count nor the literal type word
            let artist = np
                .card
                .subtitle
                .split(" · ")
                .find(|p| {
                    !p.contains("plays")
                        && !p.trim().eq_ignore_ascii_case("song")
                        && !p.trim().is_empty()
                })
                .unwrap_or("")
                .trim()
                .to_owned();
            let position = self
                .audio
                .as_ref()
                .map(|a| a.position())
                .unwrap_or(Duration::ZERO);
            s.update(
                &np.card.title,
                &artist,
                np.duration,
                position,
                self.playing,
                np.card.thumbnail.as_deref(),
            );
        }

        // keyboard: Space play/pause, Q queue, F fullscreen, Esc leaves.
        // The context lock is NOT reentrant: every ctx.* call happens
        // OUTSIDE the input closure or the frame deadlocks (the crash the
        // fullscreen key carried for weeks).
        if !ctx.egui_wants_keyboard_input() {
            let (space, q, l, f, esc) = ctx.input(|i| {
                (
                    i.key_pressed(egui::Key::Space),
                    i.key_pressed(egui::Key::Q),
                    i.key_pressed(egui::Key::L),
                    i.key_pressed(egui::Key::F),
                    i.key_pressed(egui::Key::Escape),
                )
            });
            if space {
                toggle_play(self);
            }
            if q {
                self.queue_open = !self.queue_open;
                self.lyrics_open = false;
                if self.queue_open {
                    self.panel_last = 1;
                }
            }
            if l {
                self.lyrics_open = !self.lyrics_open;
                self.queue_open = false;
                if self.lyrics_open {
                    self.panel_last = 2;
                }
            }
            // fullscreen needs a track: F and the corner button do nothing
            // while idle
            if f && self.current.is_some() {
                self.fullscreen = !self.fullscreen;
                if self.fullscreen {
                    // borderless fullscreen from a MAXIMIZED window leaves the
                    // Windows taskbar visible; drop maximize first, remember
                    // the state so leaving restores it
                    self.fs_was_maximized = ctx.input(|i| i.viewport().maximized).unwrap_or(false);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
            }
            // Esc unwinds the topmost layer: settings, then panels, then
            // fullscreen
            if esc {
                if self.settings_open {
                    self.settings_open = false;
                } else if self.queue_open || self.lyrics_open {
                    self.queue_open = false;
                    self.lyrics_open = false;
                } else if self.fullscreen {
                    self.fullscreen = false;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                }
            }
        }

        // smooth gradient change on song change: the displayed primary eases
        // toward the track's art color (~1.2s sweep) instead of snapping
        {
            let target = target_primary(self);
            let t = (ctx.input(|i| i.stable_dt).min(0.05) / 1.2).clamp(0.0, 1.0);
            self.display_primary = Some(match self.display_primary {
                Some(cur) => mix(cur, target, t),
                None => target,
            });
            let cur = self.display_primary.unwrap();
            let far = (cur.r() as i32 - target.r() as i32).abs()
                + (cur.g() as i32 - target.g() as i32).abs()
                + (cur.b() as i32 - target.b() as i32).abs();
            if far > 3 {
                ctx.request_repaint_after(Duration::from_millis(16));
            }
        }

        // deferred maximize restore after fullscreen exit (see leave_fullscreen)
        if self.restore_maximize && !self.fullscreen {
            self.restore_maximize = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
        }

        // ONE window-wide art gradient behind everything: title row, sidebar
        // and content all read as a single surface (panels are transparent
        // and layer their own subtle darkening on top)
        paint_gradient(ui.painter(), self, ui.max_rect(), 0.0);

        if self.fullscreen {
            // borderless fullscreen view: art column, lyrics, optional queue
            fullscreen_view(self, ui, &ctx);
        } else {
            top_row(self, ui, &ctx);
            // player bar spans the full window width, so it is added before the
            // sidebars; everything else sits above it (queue drawer included).
            // Hidden while idle unless the settings toggle keeps it.
            if self.current.is_some() || self.show_idle_player_bar {
                player_bar(self, ui, &ctx);
            }
            sidebar(self, ui);
            // reserve the sliding panel's width (previous frame's animation
            // value) in the layout so the content genuinely reflows instead
            // of hiding under the overlay
            let reserve_w = match self.panel_last {
                1 => self.queue_drag_width * self.panel_anim,
                2 => 400.0 * self.panel_anim,
                _ => 0.0,
            };
            panel_reserve(ui, reserve_w);
            content(self, ui);
        }

        // panel expand animation: queue / lyrics grow from the right border
        let target_anim = if self.queue_open || self.lyrics_open {
            1.0
        } else {
            0.0
        };
        // linear 260ms; converge exactly onto the target (the old else-branch
        // stepped DOWN when equal, so a settled panel oscillated 1.0 <-> 0.94
        // forever - the "spasm" and the 19px width flip)
        let step = ctx.input(|i| i.stable_dt).min(0.05) / 0.26;
        self.panel_anim = if target_anim > self.panel_anim {
            (self.panel_anim + step).min(target_anim)
        } else if target_anim < self.panel_anim {
            (self.panel_anim - step).max(target_anim)
        } else {
            target_anim
        };
        // sidebar collapse animation, same easing
        let side_target = if self.collapsed {
            64.0
        } else {
            self.expanded_width
        };
        let side_step = ctx.input(|i| i.stable_dt).min(0.05) / 0.22;
        self.sidebar_anim = if side_target > self.sidebar_anim {
            (self.sidebar_anim + side_step * 150.0).min(side_target)
        } else if side_target < self.sidebar_anim {
            (self.sidebar_anim - side_step * 150.0).max(side_target)
        } else {
            side_target
        };
        // an animation mid-flight must not wait for the 250ms idle tick or
        // the expansion plays as 2-3 jumps: keep the frame clock at ~60fps
        // until it lands
        let panel_moving = self.panel_anim > 0.001 && self.panel_anim < 0.999;
        let side_moving = (side_target - self.sidebar_anim).abs() > 0.5;
        if panel_moving || side_moving {
            ctx.request_repaint_after(Duration::from_millis(16));
        }

        // overlays paint above the panels (same order, added later); the
        // fading-out overlay must belong to the panel that was open, not
        // swap to the other one
        if self.panel_anim > 0.001 {
            let screen = ui.max_rect();
            let ease = self.panel_anim * self.panel_anim * (3.0 - 2.0 * self.panel_anim);
            let which = if self.queue_open {
                1
            } else if self.lyrics_open {
                2
            } else {
                self.panel_last
            };
            match which {
                1 => {
                    let qw = self.queue_drag_width.max(self.expanded_width.min(240.0)) * ease;
                    let top = if self.fullscreen { 12.0 } else { 44.0 };
                    queue_overlay(self, ui, &ctx, screen, qw.max(1.0), top);
                }
                2 => {
                    let lw = 400.0 * ease;
                    let top = if self.fullscreen { 12.0 } else { 44.0 };
                    let scale = if self.fullscreen { 4.0 } else { 1.0 };
                    lyrics_overlay(self, &ctx, screen, lw.max(1.0), top, scale);
                }
                _ => {}
            }
        }

        // settings dialog (account button): Aeri-style, left nav + panes
        if self.settings_open {
            settings_dialog(self, ui, &ctx);
        }

        // right-click song menu, above everything (incl. the panels)
        if self.ctx_menu.is_some() {
            draw_ctx_menu(self, ui, &ctx);
        }

        // egui only repaints on input; without a periodic tick the UI thread
        // would sit at ~1 frame until the next mouse move and never drain
        // worker results. 4 fps costs ~0.03 ms/frame (spike measurement).
        ctx.request_repaint_after(Duration::from_millis(250));
    }
}

/// OS media-key commands: map onto the same paths the keyboard uses.
fn smtc_action(app: &mut FasTubeApp, action: smtc::UiAction) {
    match action {
        smtc::UiAction::Play => {
            if let Some(audio) = &app.audio {
                audio.send(AudioCmd::Resume);
            }
            app.playing = true;
        }
        smtc::UiAction::Pause => {
            if let Some(audio) = &app.audio {
                audio.send(AudioCmd::Pause);
            }
            app.playing = false;
        }
        smtc::UiAction::Toggle => toggle_play(app),
        smtc::UiAction::Next => app.skip(1),
        smtc::UiAction::Prev => app.skip(-1),
    }
}

fn toggle_play(app: &mut FasTubeApp) {
    if let Some(audio) = &app.audio {
        if app.playing {
            audio.send(AudioCmd::Pause);
        } else {
            audio.send(AudioCmd::Resume);
        }
    }
}

fn set_style(ctx: &egui::Context) {
    ctx.style_mut_of(egui::Theme::Dark, |style| {
        let vs = &mut style.visuals;
        vs.panel_fill = BG;
        vs.window_fill = PANEL;
        vs.extreme_bg_color = PANEL2;
        vs.faint_bg_color = PANEL;
        vs.selection.bg_fill = ACCENT.gamma_multiply(0.35);
        vs.selection.stroke = egui::Stroke::new(1.0, ACCENT);
        vs.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, line());
        vs.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, line());
        vs.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, ACCENT);
        vs.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, FG);
        vs.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, DIM);
        vs.widgets.active.fg_stroke = egui::Stroke::new(1.0, FG);
        vs.override_text_color = Some(FG);
        style.spacing.item_spacing = egui::vec2(10.0, 8.0);
        style.spacing.button_padding = egui::vec2(10.0, 6.0);
        style
            .text_styles
            .insert(egui::TextStyle::Heading, egui::FontId::proportional(22.0));
        style
            .text_styles
            .insert(egui::TextStyle::Body, egui::FontId::proportional(14.0));
        style
            .text_styles
            .insert(egui::TextStyle::Button, egui::FontId::proportional(14.0));
    });
}

// ---------- top row (custom title bar) ----------

fn top_row(app: &mut FasTubeApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    egui::Panel::top("toprow")
        .frame(
            egui::Frame::default()
                .fill(egui::Color32::TRANSPARENT)
                .inner_margin(egui::Margin::same(0))
                .stroke(egui::Stroke::NONE),
        )
        .resizable(false)
        .exact_size(44.0)
        .show(ui, |ui| {
            let row_rect = ui.max_rect();
            let side_w = if app.collapsed {
                64.0
            } else {
                app.expanded_width
            };
            // ZONE RULE: the one window-wide gradient is painted once in
            // update(); zones never repaint it (a 44px repaint would run the
            // whole warm-to-black cycle inside the strip and seam against the
            // content below). The sidebar zone adds only its 5% wash:
            let left_rect = egui::Rect::from_min_max(
                row_rect.left_top(),
                egui::pos2(side_w, row_rect.bottom()),
            );
            ui.painter()
                .rect_filled(left_rect, 0.0, egui::Color32::from_black_alpha(38));
            // title-bar backdrop: ui.interact handles events WITHOUT
            // advancing the layout cursor (an allocate here would swallow
            // the whole panel and squeeze every other panel out)
            let back_resp = ui.interact(
                row_rect,
                egui::Id::unique("titlebar"),
                egui::Sense::click_and_drag(),
            );
            if back_resp.double_clicked() {
                let maximized = ctx.input(|i| i.viewport().maximized).unwrap_or(false);
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
            } else if back_resp.drag_started() {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }

            let btn = |ui: &mut egui::Ui,
                       enabled: bool,
                       icon: fn(&egui::Painter, egui::Rect, egui::Color32)|
             -> bool {
                let (r, resp) =
                    ui.allocate_exact_size(egui::vec2(30.0, 30.0), egui::Sense::click());
                let color = if enabled { FG } else { FG.gamma_multiply(0.3) };
                let hovered = resp.hovered();
                if hovered {
                    ui.painter().rect_filled(r, 8.0, FG.gamma_multiply(0.08));
                }
                icon(ui.painter(), r.shrink(7.0), color);
                resp.clicked() && enabled
            };

            // nav block + search pill sit on the content side, past the
            // sidebar edge; collapsed, the hamburger centers in the 64px
            // column instead of hugging the left border
            let nav_left = if app.collapsed {
                (side_w - 30.0) / 2.0
            } else {
                10.0
            };
            let nav_rect = egui::Rect::from_min_max(
                egui::pos2(nav_left, row_rect.top() + 6.0),
                egui::pos2(row_rect.right() - 10.0, row_rect.bottom() - 6.0),
            );
            let mut nav_ui = ui.new_child(egui::UiBuilder::new().max_rect(nav_rect));
            nav_ui.horizontal(|ui| {
                if icon_button(ui, 30.0, hamburger_icon) {
                    app.collapsed = !app.collapsed;
                }
                if !app.collapsed {
                    let (logo_r, _) =
                        ui.allocate_exact_size(egui::vec2(30.0, 22.0), egui::Sense::hover());
                    logo_mark(ui.painter(), logo_r);
                    ui.label(egui::RichText::new("FasTUBE").strong().size(16.0).color(FG));
                }
                let jump = (side_w + 6.0 - ui.cursor().left()).max(6.0);
                ui.add_space(jump);
                if btn(ui, !app.back.is_empty(), |p, r, c| chevron(p, r, c, true)) {
                    app.go_back();
                }
                if btn(ui, !app.forward.is_empty(), |p, r, c| {
                    chevron(p, r, c, false)
                }) {
                    app.go_forward();
                }
                if btn(ui, true, reload_icon) {
                    reload_page(app);
                }
                ui.add_space(10.0);

                // search pill: whole surface clickable, capped at 30% of the
                // window width so a sliding panel's heading stays clear
                let search_w = (row_rect.width() * 0.30).clamp(220.0, 420.0);
                let (pill_r, pill_resp) =
                    ui.allocate_exact_size(egui::vec2(search_w, 30.0), egui::Sense::click());
                ui.painter().rect_filled(
                    pill_r,
                    15.0,
                    if pill_resp.hovered() || app.search_focused {
                        PANEL2
                    } else {
                        egui::Color32::from_white_alpha(10)
                    },
                );
                ui.painter().rect_stroke(
                    pill_r,
                    15.0,
                    egui::Stroke::new(1.0, if app.search_focused { ACCENT } else { line() }),
                    egui::StrokeKind::Inside,
                );
                let icon_r = egui::Rect::from_center_size(
                    egui::pos2(pill_r.left() + 18.0, pill_r.center().y),
                    egui::vec2(16.0, 16.0),
                );
                magnifier_icon(ui.painter(), icon_r, DIM);

                let field_r = egui::Rect::from_min_size(
                    egui::pos2(pill_r.left() + 34.0, pill_r.top() + 3.0),
                    egui::vec2(search_w - 44.0, 24.0),
                );
                let mut field = ui.new_child(egui::UiBuilder::new().max_rect(field_r));
                field.style_mut().spacing.item_spacing = egui::vec2(0.0, 0.0);
                let edit_resp = field.add(
                    egui::TextEdit::singleline(&mut app.search)
                        .frame(egui::Frame::NONE)
                        .hint_text("Search songs, albums, artists")
                        .desired_width(field_r.width()),
                );
                app.search_focused = edit_resp.has_focus();
                if pill_resp.clicked() {
                    edit_resp.request_focus();
                }
                if edit_resp.lost_focus()
                    && ui.input(|i| i.key_pressed(egui::Key::Enter))
                    && !app.search.trim().is_empty()
                {
                    let q = app.search.trim().to_string();
                    app.last_query = q.clone();
                    let _ = app.worker.jobs_tx.send(Job::Search(q));
                }
            });

            // window strip: rounded-left rectangle with the account pfp right
            // beside the three window buttons; sized so nothing dead-spaces
            // left of the pfp
            let strip_w = 152.0;
            let strip = egui::Rect::from_min_max(
                egui::pos2(row_rect.right() - strip_w, row_rect.top()),
                row_rect.right_bottom(),
            );
            ui.painter().add(egui::epaint::RectShape::filled(
                strip,
                egui::CornerRadius {
                    nw: 0,
                    ne: 0,
                    sw: 10,
                    se: 0,
                },
                PANEL,
            ));

            // the sliding panel's heading rides IN the title-row band, at the
            // panel's left edge (left of the window strip) - "Queue" / "Lyrics"
            let panel_open = app.panel_last != 0 && app.panel_anim > 0.85;
            if panel_open && !app.fullscreen {
                let ease = app.panel_anim * app.panel_anim * (3.0 - 2.0 * app.panel_anim);
                let pw = match app.panel_last {
                    1 => app.queue_drag_width,
                    _ => 400.0,
                } * ease;
                let heading = if app.panel_last == 1 {
                    "Queue"
                } else {
                    "Lyrics"
                };
                ui.painter().text(
                    egui::pos2(row_rect.right() - pw + 16.0, row_rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    heading,
                    egui::FontId::proportional(16.0),
                    FG,
                );
            }

            // account button: real pfp (worker-fetched avatar) when loaded,
            // initials circle until then; opens the settings menu
            let pfp = egui::Rect::from_center_size(
                egui::pos2(strip.right() - 8.0 - 3.0 * 33.0 - 22.0, row_rect.center().y),
                egui::vec2(28.0, 28.0),
            );
            let pfp_resp = ui.interact(pfp, egui::Id::unique("pfp"), egui::Sense::click());
            let ring = if app.settings_open {
                ACCENT
            } else if pfp_resp.hovered() {
                FG
            } else {
                line()
            };
            // ONLY the account-menu avatar belongs here: no playlist-cover
            // fallbacks (that painted the Liked Music thumbs-up as the pfp).
            // The avatar is a CIRCLE, matching the ring.
            let pfp_thumb = app.account.as_ref().and_then(|(_, t)| t.clone());
            if let Some(thumb) = pfp_thumb {
                ui.painter().circle_filled(pfp.center(), 14.0, PANEL2);
                app.art_circle(ui, pfp, Some(&thumb));
            } else {
                let initial = app
                    .account
                    .as_ref()
                    .and_then(|(n, _)| n.chars().next())
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| "P".into());
                ui.painter().circle_filled(pfp.center(), 14.0, PANEL2);
                ui.painter().text(
                    pfp.center(),
                    egui::Align2::CENTER_CENTER,
                    initial,
                    egui::FontId::proportional(13.0),
                    FG,
                );
            }
            ui.painter()
                .circle_stroke(pfp.center(), 14.0, egui::Stroke::new(1.2, ring));
            if pfp_resp.clicked() {
                app.settings_open = !app.settings_open;
            }

            // the three window buttons, right-aligned inside the strip
            let maximized = ctx.input(|i| i.viewport().maximized).unwrap_or(false);
            let max_icon: fn(&egui::Painter, egui::Rect, egui::Color32) = if maximized {
                win_restore_icon
            } else {
                win_max_icon
            };
            let close_fn: fn(&egui::Painter, egui::Rect, egui::Color32) = win_close_icon;
            let min_fn: fn(&egui::Painter, egui::Rect, egui::Color32) = win_min_icon;
            for (i, (icon, kind)) in [(close_fn, 0u8), (max_icon, 1u8), (min_fn, 2u8)]
                .into_iter()
                .enumerate()
            {
                let r = egui::Rect::from_min_size(
                    egui::pos2(
                        strip.right() - 8.0 - (i + 1) as f32 * 33.0,
                        row_rect.top() + 7.0,
                    ),
                    egui::vec2(30.0, 30.0),
                );
                let resp =
                    ui.interact(r, egui::Id::unique("tbtn").with(kind), egui::Sense::click());
                let col = if resp.hovered() { FG } else { DIM };
                if resp.hovered() {
                    if kind == 0 {
                        ui.painter()
                            .rect_filled(r, 6.0, egui::Color32::from_rgb(0xc4, 0x2b, 0x1c));
                    } else {
                        ui.painter().rect_filled(r, 6.0, FG.gamma_multiply(0.08));
                    }
                }
                // the close glyph reads bigger; the rest share one box
                let glyph = if kind == 0 { 15.0 } else { 12.0 };
                icon(
                    ui.painter(),
                    egui::Rect::from_center_size(r.center(), egui::vec2(glyph, glyph)),
                    col,
                );
                if !resp.clicked() {
                    continue;
                }
                match kind {
                    0 => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                    1 => ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized)),
                    _ => ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true)),
                }
            }
        });
}

/// Re-fetch the page currently on screen.
fn reload_page(app: &mut FasTubeApp) {
    let job = match &app.page {
        Some(Page::Home(_)) => Some(Job::Home),
        Some(Page::Album(a)) => a
            .playlist_id
            .clone()
            .map(|id| Job::Album(id, String::new())),
        Some(Page::Artist(_)) => app.last_artist.clone().map(Job::Artist),
        Some(Page::Search(_)) if !app.last_query.is_empty() => {
            Some(Job::Search(app.last_query.clone()))
        }
        _ => None,
    };
    if let Some(job) = job {
        let _ = app.worker.jobs_tx.send(job);
    }
}

// ---------- sidebar ----------

type SidebarIcon = fn(&egui::Painter, egui::Rect, egui::Color32);

/// Transparent right-side panel reserving the sliding panel's animated
/// width, so the CentralPanel content reflows as the panel expands.
fn panel_reserve(ui: &mut egui::Ui, w: f32) {
    if w <= 1.0 {
        return;
    }
    egui::Panel::right("panel-reserve")
        .frame(
            egui::Frame::default()
                .fill(egui::Color32::TRANSPARENT)
                .inner_margin(egui::Margin::same(0))
                .stroke(egui::Stroke::NONE),
        )
        .resizable(false)
        .exact_size(w)
        .show(ui, |_ui| {});
}

fn sidebar(app: &mut FasTubeApp, ui: &mut egui::Ui) {
    let width = if app.collapsed {
        64.0
    } else {
        app.expanded_width
    };
    let is_home = matches!(app.page, Some(Page::Home(_)));
    egui::Panel::left("sidebar")
        .resizable(false)
        .exact_size(width)
        .frame(
            egui::Frame::default()
                .fill(egui::Color32::TRANSPARENT)
                .inner_margin(egui::Margin::same(0))
                .stroke(egui::Stroke::NONE),
        )
        .show(ui, |ui| {
            // sidebar zone: the window gradient + the 15% wash
            let rect = ui.max_rect();
            ui.painter()
                .rect_filled(rect, 0.0, egui::Color32::from_black_alpha(38));
            let inner = rect.shrink2(egui::vec2(10.0, 4.0));
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(inner));

            let item = |ui: &mut egui::Ui,
                        app: &mut FasTubeApp,
                        label: &str,
                        icon: SidebarIcon,
                        active: bool,
                        action: &mut dyn FnMut(&mut FasTubeApp)| {
                let icon_r = 31.0;
                if app.collapsed {
                    // the inner ui is inset 10px; use its own width so the
                    // icon lands dead-center in the column, not off to one
                    // side
                    let w = ui.available_width();
                    let (r, resp) =
                        ui.allocate_exact_size(egui::vec2(w, icon_r + 8.0), egui::Sense::click());
                    let col = if active { FG } else { DIM };
                    if resp.hovered() || active {
                        let pill = if active {
                            egui::Color32::from_white_alpha(26)
                        } else {
                            egui::Color32::from_white_alpha(14)
                        };
                        ui.painter()
                            .rect_filled(r.shrink2(egui::vec2(4.0, 2.0)), 8.0, pill);
                    }
                    icon(
                        ui.painter(),
                        egui::Rect::from_center_size(r.center(), egui::vec2(icon_r, icon_r)),
                        col,
                    );
                    if resp.clicked() {
                        action(app);
                    }
                } else {
                    let (r, resp) = ui
                        .allocate_exact_size(egui::vec2(width - 20.0, 38.0), egui::Sense::click());
                    if resp.hovered() || active {
                        let pill = if active {
                            egui::Color32::from_white_alpha(26)
                        } else {
                            egui::Color32::from_white_alpha(14)
                        };
                        ui.painter().rect_filled(r, 8.0, pill);
                    }
                    icon(
                        ui.painter(),
                        egui::Rect::from_center_size(
                            egui::pos2(r.left() + 26.0, r.center().y),
                            egui::vec2(24.0, 24.0),
                        ),
                        if active { FG } else { DIM },
                    );
                    ui.painter().text(
                        egui::pos2(r.left() + 40.0, r.center().y),
                        egui::Align2::LEFT_CENTER,
                        label,
                        egui::FontId::proportional(13.5),
                        if active { FG } else { DIM },
                    );
                    if resp.clicked() {
                        action(app);
                    }
                }
            };

            ui.add_space(4.0);
            ui.spacing_mut().item_spacing.y = 2.0;

            item(&mut ui, app, "Home", home_icon, is_home, &mut |app| {
                if !matches!(app.page, Some(Page::Home(_))) {
                    let _ = app.worker.jobs_tx.send(Job::Home);
                }
            });
            item(&mut ui, app, "Explore", compass_icon, false, &mut |app| {
                let _ = app.worker.jobs_tx.send(Job::Explore);
            });
            item(&mut ui, app, "Library", library_icon, false, &mut |app| {
                if !matches!(app.page, Some(Page::Library)) {
                    app.push_page(Page::Library);
                }
            });
            separator(&mut ui, width);

            if !app.library.is_empty() && !app.collapsed {
                ui.label(
                    egui::RichText::new("PLAYLISTS")
                        .size(11.0)
                        .strong()
                        .color(DIM),
                );
                ui.add_space(2.0);
                ui.spacing_mut().item_spacing.y = 1.0;
                for (id, title, thumb) in app.library.clone() {
                    let (r, resp) = ui
                        .allocate_exact_size(egui::vec2(width - 20.0, 48.0), egui::Sense::click());
                    if resp.hovered() {
                        ui.painter()
                            .rect_filled(r, 8.0, egui::Color32::from_white_alpha(16));
                    }
                    let art = egui::Rect::from_center_size(
                        egui::pos2(r.left() + 28.0, r.center().y),
                        egui::vec2(38.0, 38.0),
                    );
                    ui.painter().rect_filled(art, squircle_radius(art), PANEL2);
                    if !thumb.is_empty() {
                        app.art(&mut ui, art, Some(thumb.as_str()), 6);
                    } else {
                        let letter = title.chars().next().unwrap_or('#').to_string();
                        ui.painter().text(
                            art.center(),
                            egui::Align2::CENTER_CENTER,
                            letter,
                            egui::FontId::proportional(14.0),
                            DIM,
                        );
                    }
                    ui.painter().text(
                        egui::pos2(r.left() + 52.0, r.center().y),
                        egui::Align2::LEFT_CENTER,
                        &title,
                        egui::FontId::proportional(13.0),
                        FG,
                    );
                    // hover underline: the row navigates to the playlist page
                    if resp.hovered() {
                        let w = text_w(&ui, &title, 13.0).min(r.right() - r.left() - 60.0);
                        ui.painter().line_segment(
                            [
                                egui::pos2(r.left() + 52.0, r.bottom() - 7.0),
                                egui::pos2(r.left() + 52.0 + w, r.bottom() - 7.0),
                            ],
                            egui::Stroke::new(1.0, FG.gamma_multiply(0.45)),
                        );
                    }
                    if resp.clicked() {
                        let _ = app
                            .worker
                            .jobs_tx
                            .send(Job::Album(format!("VL{id}"), title.clone()));
                    }
                }
            } else if !app.library.is_empty() {
                // collapsed: the playlists become their cover icons
                ui.add_space(4.0);
                ui.spacing_mut().item_spacing.y = 4.0;
                for (id, title, thumb) in app.library.clone() {
                    let w = ui.available_width();
                    let (r, resp) =
                        ui.allocate_exact_size(egui::vec2(w, 44.0), egui::Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(
                            r.shrink2(egui::vec2(4.0, 2.0)),
                            8.0,
                            egui::Color32::from_white_alpha(16),
                        );
                    }
                    let art = egui::Rect::from_center_size(r.center(), egui::vec2(38.0, 38.0));
                    ui.painter().rect_filled(art, squircle_radius(art), PANEL2);
                    if !thumb.is_empty() {
                        app.art(&mut ui, art, Some(thumb.as_str()), 6);
                    } else {
                        let letter = title.chars().next().unwrap_or('#').to_string();
                        ui.painter().text(
                            art.center(),
                            egui::Align2::CENTER_CENTER,
                            letter,
                            egui::FontId::proportional(13.0),
                            DIM,
                        );
                    }
                    if resp.clicked() {
                        let _ = app
                            .worker
                            .jobs_tx
                            .send(Job::Album(format!("VL{id}"), title.clone()));
                    }
                }
            }

            // resize handle on the right edge (expanded only); the width
            // survives collapse/expand and is persisted on release
            if !app.collapsed {
                let hr = egui::Rect::from_min_max(
                    egui::pos2(rect.right() - 3.0, rect.top()),
                    egui::pos2(rect.right() + 2.0, rect.bottom()),
                );
                let hresp =
                    ui.interact(hr, egui::Id::unique("sidebar-resize"), egui::Sense::drag());
                if hresp.dragged() {
                    app.expanded_width =
                        (app.expanded_width + hresp.drag_delta().x).clamp(180.0, 420.0);
                }
                if hresp.drag_stopped() {
                    let path = worker::settings_path();
                    let mut st = fastube_core::Settings::load(&path);
                    st.sidebar_width = Some(app.expanded_width);
                    st.save(&path).ok();
                }
                if hresp.hovered() || hresp.dragged() {
                    ui.painter().line_segment(
                        [
                            egui::pos2(rect.right() - 1.0, rect.top() + 4.0),
                            egui::pos2(rect.right() - 1.0, rect.bottom() - 4.0),
                        ],
                        egui::Stroke::new(2.0, ACCENT),
                    );
                }
            }
        });
}

fn separator(ui: &mut egui::Ui, width: f32) {
    ui.add_space(6.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width - 24.0, 1.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 0.0, line());
    ui.add_space(6.0);
}

// ---------- queue drawer ----------

// ---------- sliding panels (queue / lyrics) ----------

/// The queue panel: expands from the right border, full window height,
/// resizable by its left edge (240..440px, persisted on release).
fn queue_overlay(
    app: &mut FasTubeApp,
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    screen: egui::Rect,
    w: f32,
    top: f32,
) {
    // Browse mode starts below the title row (the title bar sits above the
    // panel and its gradient continues through the panel below); fullscreen
    // has no title bar, so the panel rides higher. The heading text lives in
    // the title row band in browse mode and at the panel top in fullscreen.
    let rect = egui::Rect::from_min_max(
        egui::pos2((screen.right() - w).max(screen.left()), screen.top() + top),
        egui::pos2(screen.right(), screen.bottom() - 72.0),
    );
    egui::Area::new(egui::Id::unique("queue-overlay"))
        .fixed_pos(rect.left_top())
        .order(egui::Order::Tooltip)
        .show(ctx, |ui| {
            ui.set_clip_rect(rect);
            ui.set_min_size(rect.size());
            // sidebar zone rule: the window gradient behind + the 15% wash
            ui.painter()
                .rect_filled(rect, 0.0, egui::Color32::from_black_alpha(38));
            let pad_top = if top > 20.0 { 18.0 } else { 10.0 };
            let inner = rect.shrink2(egui::vec2(14.0, pad_top));
            let mut col = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(inner)
                    .layout(egui::Layout::top_down(egui::Align::LEFT)),
            );
            if top <= 20.0 {
                col.label(egui::RichText::new("Queue").heading().strong().color(FG));
                col.add_space(6.0);
            }
            let np = app.current.as_ref().map(|n| (n.card.clone(), n.duration));
            if let Some((card, _)) = &np {
                col.label(
                    egui::RichText::new("NOW PLAYING")
                        .small()
                        .strong()
                        .color(ACCENT),
                );
                panel_song_row(app, &mut col, card, true);
                col.add_space(8.0);
            }
            col.label(egui::RichText::new("NEXT UP").small().strong().color(DIM));
            let rows: Vec<SearchCard> = app.queue.clone();
            if np.is_none() && rows.is_empty() {
                col.add_space(10.0);
                col.label(
                    egui::RichText::new("Nothing queued yet. Play a song or a mix.")
                        .size(12.5)
                        .color(DIM),
                );
            }
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(&mut col, |ui| {
                    // ScrollArea lays out content in two passes and offers a
                    // zero-width first pass; pin the width or the rows
                    // collapse into slivers at the panel's left edge. The
                    // panel animates from width 0, so clamp above negative.
                    ui.set_min_width((rect.width() - 28.0).max(0.0));
                    for (idx, card) in rows.iter().enumerate() {
                        let hit = panel_song_row(app, ui, card, false);
                        if hit {
                            app.jump_to(idx);
                        }
                    }
                });
        });

    // resize handle on the left edge
    let handle = egui::Rect::from_min_max(
        egui::pos2(rect.left() - 2.0, rect.top()),
        egui::pos2(rect.left() + 3.0, rect.bottom()),
    );
    let hresp = ui.interact(
        handle,
        egui::Id::unique("queue-resize"),
        egui::Sense::drag(),
    );
    if hresp.dragged() {
        let dx = hresp.drag_delta().x;
        app.queue_drag_width = (app.queue_drag_width - dx).clamp(240.0, 440.0);
    }
    if hresp.drag_stopped() {
        let path = worker::settings_path();
        let mut st = fastube_core::Settings::load(&path);
        st.queue_width = Some(app.queue_drag_width);
        st.save(&path).ok();
    }
    if hresp.hovered() || hresp.dragged() {
        ui.painter().line_segment(
            [
                egui::pos2(rect.left() - 1.0, rect.top() + 4.0),
                egui::pos2(rect.left() - 1.0, rect.bottom() - 4.0),
            ],
            egui::Stroke::new(2.0, ACCENT),
        );
    }
}

/// Lyrics panel: same expansion, 400px, mock synced lines until the lyrics
/// providers land. The active line animates (position scroll + per-line
/// size/color lerp) instead of jumping.
fn lyrics_overlay(
    app: &mut FasTubeApp,
    ctx: &egui::Context,
    screen: egui::Rect,
    w: f32,
    top: f32,
    font_scale: f32,
) {
    let rect = egui::Rect::from_min_max(
        egui::pos2((screen.right() - w).max(screen.left()), screen.top() + top),
        egui::pos2(screen.right(), screen.bottom() - 72.0),
    );
    egui::Area::new(egui::Id::unique("lyrics-overlay"))
        .fixed_pos(rect.left_top())
        .order(egui::Order::Tooltip)
        .show(ctx, |ui| {
            ui.set_clip_rect(rect);
            ui.set_min_size(rect.size());
            // sidebar zone rule: the window gradient behind + the 15% wash
            ui.painter()
                .rect_filled(rect, 0.0, egui::Color32::from_black_alpha(38));
            let view = lyric_view(app);
            let lines = match view {
                LyricView::Lines(l) => l,
                LyricView::Hint(h) => {
                    if !h.is_empty() {
                        ui.painter().text(
                            egui::pos2(rect.left() + 24.0, rect.center().y),
                            egui::Align2::LEFT_CENTER,
                            h,
                            egui::FontId::proportional(13.0),
                            DIM,
                        );
                    }
                    return;
                }
            };
            let pos = app
                .audio
                .as_ref()
                .map(|a| a.position().as_secs_f64())
                .unwrap_or(0.0);
            // synced: active = the last line whose time has arrived
            let act = match &lines {
                LyricLines::Synced(s) => s
                    .iter()
                    .enumerate()
                    .rev()
                    .find(|(_, (t, _))| *t <= pos)
                    .map(|(i, _)| i)
                    .unwrap_or(0),
                LyricLines::Plain(_) => usize::MAX,
            };
            // eased active-line position: the list scrolls and each line's
            // size/color lerp by distance to it
            let anim =
                ctx.animate_value_with_time(egui::Id::unique("lyrics-active"), act as f32, 0.35);
            let pad_top = if top > 20.0 { 18.0 } else { 10.0 };
            let base = 14.0 * font_scale;
            let active = 19.0 * font_scale;
            let row_h = active * 1.75;
            // keep the active line around 38% of the panel height
            let scroll = anim.min(lines.len() as f32 - 1.0).max(0.0) * row_h - rect.height() * 0.38
                + pad_top;
            let painter = ui.painter().clone();
            for i in 0..lines.len() {
                let line = lines.line(i);
                let d = (i as f32 - anim).abs();
                let t = (1.0 - (d / 1.6).clamp(0.0, 1.0)).powf(1.6);
                let size = base + (active - base) * t;
                let alpha = (60.0 + 195.0 * t) as u8;
                let y = rect.top() + pad_top + i as f32 * row_h - scroll;
                if y < rect.top() - row_h || y > rect.bottom() + row_h {
                    continue;
                }
                let x = rect.left() + 24.0;
                painter.text(
                    egui::pos2(x, y),
                    egui::Align2::LEFT_CENTER,
                    line,
                    egui::FontId::proportional(size),
                    egui::Color32::from_rgba_unmultiplied(FG.r(), FG.g(), FG.b(), alpha),
                );
            }
            // keep animating while lines move
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        });
}

/// What the lyrics surface should draw for the app's current state.
enum LyricView {
    /// Real lines (synced = (time, text), plain = unsynced list)
    Lines(LyricLines),
    /// A dim hint line (no track / nothing found); empty string = blank
    Hint(String),
}

enum LyricLines {
    Synced(Vec<(f64, String)>),
    Plain(Vec<String>),
}

impl LyricLines {
    fn len(&self) -> usize {
        match self {
            LyricLines::Synced(s) => s.len(),
            LyricLines::Plain(p) => p.len(),
        }
    }
    fn line(&self, i: usize) -> &str {
        match self {
            LyricLines::Synced(s) => s[i].1.as_str(),
            LyricLines::Plain(p) => p[i].as_str(),
        }
    }
}

fn lyric_view(app: &FasTubeApp) -> LyricView {
    if app.current.is_none() {
        // no track: the panel stays an empty surface (fake lines were the bug)
        return LyricView::Hint(String::new());
    }
    match &app.lyrics {
        Some(l) => {
            if let Some(s) = &l.synced {
                LyricView::Lines(LyricLines::Synced(s.clone()))
            } else if let Some(p) = &l.plain {
                LyricView::Lines(LyricLines::Plain(p.lines().map(str::to_owned).collect()))
            } else {
                LyricView::Hint("No lyrics found for this track.".into())
            }
        }
        // still fetching: blank rather than a transient loading string
        None => LyricView::Hint(String::new()),
    }
}

/// One queue row on a panel; returns true when clicked (jump to song).
fn panel_song_row(app: &mut FasTubeApp, ui: &mut egui::Ui, card: &SearchCard, now: bool) -> bool {
    let row_rect = egui::Rect::from_min_size(
        ui.cursor().left_top(),
        egui::vec2(ui.available_width(), 56.0),
    );
    // same lighten pill + play badge as every other row
    let row_hover = ui
        .input(|i| i.pointer.hover_pos())
        .is_some_and(|m| row_rect.contains(m));
    if row_hover {
        hover_pill(ui, row_rect);
    }
    let resp = ui
        .horizontal(|ui| {
            let (r, _art) = ui.allocate_exact_size(egui::vec2(40.0, 40.0), egui::Sense::hover());
            ui.painter().rect_filled(r, squircle_radius(r), PANEL2);
            if let Some(url) = &card.thumbnail {
                app.art(ui, r, Some(url), 4);
            } else {
                note_icon(ui.painter(), r, DIM);
            }
            if row_hover {
                play_badge(ui, r);
            }
            ui.add_space(12.0);
            let title_r = ui
                .vertical(|ui| {
                    let t = ui
                        .add(
                            egui::Label::new(
                                egui::RichText::new(&card.title)
                                    .size(13.5)
                                    .strong()
                                    .color(if now { ACCENT } else { FG }),
                            )
                            .truncate(),
                        )
                        .rect;
                    ui.add(
                        egui::Label::new(egui::RichText::new(&card.subtitle).size(12.0).color(DIM))
                            .truncate(),
                    );
                    t
                })
                .inner;
            // same underline affordance: the queue title navigates to the album
            if row_hover && card.album_id.is_some() {
                let w = text_w(ui, &card.title, 13.5).min(title_r.width());
                ui.painter().line_segment(
                    [
                        egui::pos2(title_r.left(), title_r.bottom() + 1.0),
                        egui::pos2(title_r.left() + w, title_r.bottom() + 1.0),
                    ],
                    egui::Stroke::new(1.0, FG.gamma_multiply(0.45)),
                );
            }
        })
        .response;
    let resp = ui.interact(
        resp.rect,
        egui::Id::unique(("panel-row", &card.title, resp.rect.left() as i32)),
        egui::Sense::click(),
    );
    // right-click opens the song context menu
    if resp.secondary_clicked() {
        let pos = resp
            .interact_pointer_pos()
            .unwrap_or_else(|| resp.rect.center());
        app.ctx_menu = Some((card.clone(), pos));
    }
    resp.clicked()
}

/// Aeri-style settings dialog: left category nav, content pane, backdrop.
/// Backdrop and dialog live in Tooltip-order areas so they sit above the
/// sliding panels; the dialog is created after the backdrop, so within the
/// same order it paints on top.
fn settings_dialog(app: &mut FasTubeApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    let screen = ui.max_rect();
    egui::Area::new(egui::Id::unique("settings-back"))
        .fixed_pos(screen.left_top())
        .order(egui::Order::Tooltip)
        .show(ctx, |ui| {
            ui.set_min_size(screen.size());
            ui.painter()
                .rect_filled(screen, 0.0, egui::Color32::from_black_alpha(140));
            let back = ui.interact(
                screen,
                egui::Id::unique("settings-back-click"),
                egui::Sense::click(),
            );
            if back.clicked() {
                app.settings_open = false;
            }
        });

    let size = egui::vec2(
        (screen.width() * 0.62).clamp(560.0, 920.0),
        (screen.height() * 0.8).min(620.0),
    );
    let rect = egui::Rect::from_center_size(screen.center(), size);
    egui::Area::new(egui::Id::unique("settings-dialog"))
        .fixed_pos(rect.left_top())
        .order(egui::Order::Tooltip)
        .show(ctx, |ui| {
            ui.set_clip_rect(rect);
            ui.painter()
                .rect_filled(rect, 12.0, egui::Color32::from_rgb(0x14, 0x14, 0x19));
            let nav_w = 230.0;
            let nav_rect = egui::Rect::from_min_max(rect.left_top(), egui::pos2(rect.left() + nav_w, rect.bottom()));
            let pane_rect = egui::Rect::from_min_max(
                egui::pos2(rect.left() + nav_w, rect.top()),
                rect.right_bottom(),
            );

            // left nav
            let mut nav = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(nav_rect.shrink2(egui::vec2(12.0, 14.0)))
                    .layout(egui::Layout::top_down(egui::Align::LEFT)),
            );
            nav.style_mut().spacing.item_spacing = egui::vec2(0.0, 2.0);
            let cats: [(&str, &[&str]); 4] = [
                ("LISTENING", &["Playback", "Sound", "Equalizer", "Lyrics", "Music videos"]),
                ("LOOK", &["Themes", "Appearance", "Mini player"]),
                ("ACCOUNTS", &["Account", "Connections", "Discord"]),
                ("APP", &["General", "Downloads", "Keyboard shortcuts", "Advanced", "About"]),
            ];
            let names: Vec<&str> = cats.iter().flat_map(|(_, items)| items.iter().copied()).collect();
            let mut idx = 0usize;
            for (cat, items) in cats {
                nav.add_space(8.0);
                nav.label(
                    egui::RichText::new((*cat).to_string())
                        .size(10.5)
                        .strong()
                        .color(DIM),
                );
                for item in items {
                    let on = app.settings_pane as usize % names.len() == idx;
                    let (r, resp) = nav.allocate_exact_size(egui::vec2(nav_w - 24.0, 32.0), egui::Sense::click());
                    if resp.hovered() || on {
                        nav.painter()
                            .rect_filled(r, 8.0, egui::Color32::from_white_alpha(if on { 20 } else { 12 }));
                    }
                    nav.painter().text(
                        egui::pos2(r.left() + 10.0, r.center().y),
                        egui::Align2::LEFT_CENTER,
                        (*item).to_string(),
                        egui::FontId::proportional(13.0),
                        if on { FG } else { DIM },
                    );
                    if resp.clicked() {
                        app.settings_pane = idx as u8;
                    }
                    idx += 1;
                }
            }

            // content pane
            let mut pane = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(pane_rect.shrink2(egui::vec2(24.0, 20.0)))
                    .layout(egui::Layout::top_down(egui::Align::LEFT)),
            );
            pane.add_space(4.0);
            let pane_names: Vec<&str> = names.clone();
            let sel = pane_names
                .get(app.settings_pane as usize % pane_names.len().max(1))
                .copied()
                .unwrap_or("Appearance");
            pane.label(egui::RichText::new(sel.to_string()).size(19.0).strong().color(FG));
            pane.add_space(14.0);
            match sel {
                "Account" => {
                    let acct = app
                        .account
                        .clone()
                        .unwrap_or_else(|| ("PixelAsh".into(), None));
                    pane.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(egui::vec2(44.0, 44.0), egui::Sense::hover());
                        ui.painter().circle_filled(r.center(), 22.0, PANEL2);
                        if let Some(thumb) = &acct.1 {
                            app.art(ui, r, Some(thumb), 4);
                        } else {
                            ui.painter().text(
                                r.center(),
                                egui::Align2::CENTER_CENTER,
                                acct.0.chars().next().unwrap_or('A').to_string(),
                                egui::FontId::proportional(17.0),
                                FG,
                            );
                        }
                        ui.add_space(12.0);
                        ui.vertical(|ui| {
                            ui.label(egui::RichText::new(&acct.0).strong().color(FG));
                            ui.label(
                                egui::RichText::new(
                                    "Signed in with Google. Your home feed, library and likes come from this account. Saved encrypted in Windows Credential Manager.",
                                )
                                .size(12.0)
                                .color(DIM),
                            );
                        });
                    });
                    pane.add_space(10.0);
                    if pane
                        .add(
                            egui::Button::new(
                                egui::RichText::new("Sign out").size(12.5).color(FG),
                            )
                            .fill(PANEL2)
                            .corner_radius(egui::CornerRadius::same(9)),
                        )
                        .clicked()
                    {
                        // sign-out lands with the cookie capture flow
                    }
                }
                "Appearance" => {
                    toggle_row(&mut pane, "Keep player bar when idle", &mut app.show_idle_player_bar);
                    pane.add_space(8.0);
                    pane.label(egui::RichText::new("Accent tint (drives the gradients)").color(FG));
                    pane.add_space(6.0);
                    pane.horizontal(|ui| {
                        const SWATCHES: [(&str, &str); 5] = [
                            ("#9a52ff", "purple"),
                            ("#e8624c", "red"),
                            ("#3b82f6", "blue"),
                            ("#22c55e", "green"),
                            ("#f59e0b", "amber"),
                        ];
                        let chosen = app
                            .accent_tint
                            .clone()
                            .unwrap_or_else(|| "#9a52ff".to_string());
                        for (hex, name) in SWATCHES {
                            let rgb = egui::Color32::from_hex(hex).unwrap_or(ACCENT);
                            let (r, resp) = ui.allocate_exact_size(egui::vec2(26.0, 26.0), egui::Sense::click());
                            ui.painter().circle_filled(r.center(), 13.0, rgb);
                            if chosen == hex {
                                ui.painter().circle_stroke(
                                    r.center(),
                                    14.0,
                                    egui::Stroke::new(2.0, FG),
                                );
                            }
                            if resp.clicked() {
                                app.accent_tint = Some(hex.to_string());
                                let path = worker::settings_path();
                                let mut st = fastube_core::Settings::load(&path);
                                st.accent_tint = Some(hex.to_string());
                                st.save(&path).ok();
                            }
                            let _ = name;
                        }
                    });
                    pane.add_space(10.0);
                    pane.label(
                        egui::RichText::new("Crossfade is disabled for now (stability fix).")
                            .size(11.5)
                            .color(DIM),
                    );
                }
                "General" => {
                    toggle_row(&mut pane, "Radio autoplay", &mut app.radio_autoplay);
                    pane.add_space(10.0);
                    let cache_btn = pane
                        .add(
                            egui::Button::new(
                                egui::RichText::new("Clear art cache").size(12.5).color(FG),
                            )
                            .fill(PANEL2)
                            .corner_radius(egui::CornerRadius::same(9)),
                        )
                        .clicked();
                    if cache_btn {
                        let freed = worker::clear_art_cache();
                        pane.label(
                            egui::RichText::new(format!(
                                "Cleared {:.1} MB of cached album art.",
                                freed as f32 / 1_048_576.0
                            ))
                            .size(11.5)
                            .color(DIM),
                        );
                    }
                    pane.add_space(8.0);
                    pane.label(
                        egui::RichText::new("Every setting here is a preference you can judge.")
                            .size(11.5)
                            .color(DIM),
                    );
                }
                _ => {
                    pane.label(
                        egui::RichText::new("Options for this section land here.")
                            .size(12.0)
                            .color(DIM),
                    );
                }
            }
            // persist toggle flips
            {
                let path = worker::settings_path();
                let mut st = fastube_core::Settings::load(&path);
                if st.radio_autoplay != app.radio_autoplay
                    || st.show_idle_player_bar != app.show_idle_player_bar
                {
                    st.radio_autoplay = app.radio_autoplay;
                    st.show_idle_player_bar = app.show_idle_player_bar;
                    st.save(&path).ok();
                }
            }
            // close X
            let xr = egui::Rect::from_center_size(
                egui::pos2(rect.right() - 22.0, rect.top() + 22.0),
                egui::vec2(28.0, 28.0),
            );
            let xresp = ui.interact(xr, egui::Id::unique("settings-x"), egui::Sense::click());
            if xresp.hovered() {
                ui.painter().rect_filled(xr, 6.0, egui::Color32::from_white_alpha(14));
            }
            win_close_icon(
                ui.painter(),
                egui::Rect::from_center_size(xr.center(), egui::vec2(12.0, 12.0)),
                DIM,
            );
            if xresp.clicked() {
                app.settings_open = false;
            }
        });
}

// ---------- fullscreen view ----------

/// Leave the fullscreen view and the OS-fullscreen window state together;
/// maximize is restored the NEXT frame (same-batch commands get swallowed by
/// the fullscreen teardown on Windows).
fn leave_fullscreen(app: &mut FasTubeApp, ctx: &egui::Context) {
    app.fullscreen = false;
    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
    if app.fs_was_maximized {
        app.restore_maximize = true;
    }
}

/// The fullscreen view per the hi-fi mock: album art centred with a vertical
/// volume bar beside it, meta + seek + transport under the art, the lyrics
/// column to the right, queue slides in with Q at 15% width. Entered only by
/// F or the player bar's corner button; left by the top-left X, F, or Esc.
fn fullscreen_view(app: &mut FasTubeApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    egui::CentralPanel::default()
        .frame(egui::Frame::default().fill(egui::Color32::TRANSPARENT))
        .show(ui, |ui| {
            let screen = ui.max_rect();
            let p = ui.painter().clone();
            // the window-wide gradient from update() shows through

            // window controls, top right: ONLY the X that leaves fullscreen
            // (spec: exactly one button)
            let r = egui::Rect::from_min_size(
                egui::pos2(screen.right() - 48.0, screen.top() + 8.0),
                egui::vec2(38.0, 30.0),
            );
            let resp = ui.interact(r, egui::Id::unique("fs-wbtn"), egui::Sense::click());
            let col = if resp.hovered() { FG } else { DIM };
            if resp.hovered() {
                p.rect_filled(r, 6.0, FG.gamma_multiply(0.08));
            }
            win_close_icon(
                &p,
                egui::Rect::from_center_size(r.center(), egui::vec2(12.0, 12.0)),
                col,
            );
            if resp.clicked() {
                leave_fullscreen(app, ctx);
            }

            // columns: art zone + lyrics column CONTRACT/EXPAND animated when
            // the queue opens or closes (same feel as the browse panel)
            let fs_anim = ctx.animate_value_with_time(
                egui::Id::unique("fs-queue-anim"),
                if app.queue_open { 1.0 } else { 0.0 },
                0.28,
            );
            let queue_w = app.queue_drag_width.max(240.0) * fs_anim;
            let area_w = screen.width() - queue_w;
            // art zone = the left half of the remaining area, art centred in it
            let art_cx = screen.left() + area_w * 0.25;
            let lyr_cx = screen.left() + area_w * 0.72;

            let np = app.current.as_ref().map(|n| (n.card.clone(), n.duration));

            // art + vertical volume block; the whole block (art + meta + seek
            // + transport) is vertically centred in its zone
            let art_side = screen
                .height()
                .mul_add(0.52, 0.0)
                .min(area_w * 0.36)
                .max(220.0);
            let block_h = art_side + 206.0;
            let art_top = ((screen.height() - block_h) / 2.0).max(40.0);
            let art = egui::Rect::from_min_size(
                egui::pos2(art_cx - art_side / 2.0, art_top),
                egui::vec2(art_side, art_side),
            );
            p.rect_filled(art, squircle_radius(art) as f32, PANEL2);
            if let Some((card, _)) = &np {
                p.text(
                    art.center(),
                    egui::Align2::CENTER_CENTER,
                    card.title.chars().next().unwrap_or('#').to_string(),
                    egui::FontId::proportional(art_side * 0.32),
                    ACCENT.gamma_multiply(1.4),
                );
                app.art(ui, art, card.thumbnail.as_deref(), 12);
            } else {
                p.text(
                    art.center(),
                    egui::Align2::CENTER_CENTER,
                    "Nothing playing",
                    egui::FontId::proportional(14.0),
                    DIM,
                );
            }

            // vertical volume bar matches the art height
            let vol_h = art_side;
            let vol = egui::Rect::from_min_size(
                egui::pos2(art.left() - 52.0, art.center().y - vol_h / 2.0),
                egui::vec2(6.0, vol_h),
            );
            let vresp = ui.interact(
                vol.expand(6.0),
                egui::Id::unique("fs-vol"),
                egui::Sense::click_and_drag(),
            );
            p.rect_filled(vol, 3.0, line());
            p.rect_filled(
                egui::Rect::from_min_max(
                    egui::pos2(vol.left(), vol.bottom() - vol.height() * app.volume),
                    vol.right_bottom(),
                ),
                3.0,
                FG,
            );
            p.text(
                egui::pos2(vol.center().x, vol.bottom() + 16.0),
                egui::Align2::CENTER_CENTER,
                format!("{}%", (app.volume * 100.0).round() as i32),
                egui::FontId::proportional(11.0),
                DIM,
            );
            if (vresp.dragged() || vresp.clicked())
                && let Some(pos) = vresp.interact_pointer_pos()
            {
                app.volume = ((vol.bottom() - pos.y) / vol.height()).clamp(0.0, 1.0);
                if let Some(audio) = &app.audio {
                    audio.send(AudioCmd::Volume(app.volume));
                }
                if vresp.drag_stopped() {
                    persist_volume(app);
                }
            }

            // meta + seek + transport under the art (mock: ctl-col)
            let meta_y = art.bottom() + 28.0;
            if let Some((card, _dur)) = &np {
                p.text(
                    egui::pos2(art_cx, meta_y),
                    egui::Align2::CENTER_CENTER,
                    &card.title,
                    egui::FontId::proportional(17.0),
                    FG,
                );
                p.text(
                    egui::pos2(art_cx, meta_y + 24.0),
                    egui::Align2::CENTER_CENTER,
                    &card.subtitle,
                    egui::FontId::proportional(12.5),
                    DIM,
                );
            } else {
                p.text(
                    egui::pos2(art_cx, meta_y),
                    egui::Align2::CENTER_CENTER,
                    "Search a song and hit enter to start",
                    egui::FontId::proportional(13.0),
                    DIM,
                );
            }

            // seek track = EXACTLY the art width; the time labels sit above
            // its ends so the whole row stays inside the art's span
            let track_w = art_side;
            let seek_y = meta_y + 58.0;
            let seek = egui::Rect::from_min_size(
                egui::pos2(art.left(), seek_y - 1.5),
                egui::vec2(track_w, 3.0),
            );
            let sresp = ui.interact(
                seek.expand(6.0),
                egui::Id::unique("fs-seek"),
                egui::Sense::click_and_drag(),
            );
            let progress = progress_of(app);
            let mut fill_w = seek.width() * progress;
            let mut drag_frac: Option<f32> = None;
            if let Some(pos) = sresp.interact_pointer_pos()
                && sresp.dragged()
            {
                drag_frac = Some(((pos.x - seek.left()) / seek.width()).clamp(0.0, 1.0));
            }
            if (sresp.drag_stopped() || sresp.clicked())
                && let Some(pos) = sresp.interact_pointer_pos()
                && let Some((_, dur)) = &np
                && let Some(audio) = &app.audio
            {
                let frac = ((pos.x - seek.left()) / seek.width()).clamp(0.0, 1.0);
                let target = Duration::from_secs_f64(frac as f64 * dur.as_secs_f64());
                audio.send(AudioCmd::Seek(target));
                app.seek_target = Some(target);
            }
            if let Some(frac) = drag_frac {
                fill_w = seek.width() * frac;
            } else if let (Some(target), Some((_, dur))) = (&app.seek_target, &np) {
                let near = app.audio.as_ref().is_some_and(|a| {
                    (a.position().as_secs_f64() - target.as_secs_f64()).abs() < 2.0
                });
                if near {
                    app.seek_target = None;
                } else {
                    fill_w =
                        seek.width() * (target.as_secs_f64() / dur.as_secs_f64().max(1.0)) as f32;
                }
            }
            p.rect_filled(seek, 1.5, line());
            p.rect_filled(
                egui::Rect::from_min_size(seek.left_top(), egui::vec2(fill_w, 3.0)),
                1.5,
                progress_color(app),
            );
            let pos = app
                .audio
                .as_ref()
                .map(|a| a.position())
                .unwrap_or(Duration::ZERO);
            p.text(
                egui::pos2(seek.left(), seek.top() - 10.0),
                egui::Align2::LEFT_BOTTOM,
                fmt_time(pos),
                egui::FontId::proportional(10.5),
                DIM,
            );
            if let Some((_, dur)) = &np {
                p.text(
                    egui::pos2(seek.right(), seek.top() - 10.0),
                    egui::Align2::RIGHT_BOTTOM,
                    fmt_time(*dur),
                    egui::FontId::proportional(10.5),
                    DIM,
                );
            }

            // transport row: shuffle prev play next repeat
            let t_y = seek_y + 34.0;
            let slots = [-70.0f32, -35.0, 0.0, 35.0, 70.0];
            let labels = ["shuffle", "prev", "play", "next", "repeat"];
            for (slot, label) in slots.iter().zip(labels) {
                let center = egui::pos2(art_cx + slot, t_y);
                match label {
                    "shuffle" => {
                        if bar_icon_state(ui, center, shuffle_icon, app.shuffle, 20.0) {
                            app.toggle_shuffle();
                        }
                        state_dot(ui, center, primary(app), app.shuffle, false);
                    }
                    "prev" => {
                        if bar_icon(ui, center, prev_icon) {
                            app.skip(-1);
                        }
                    }
                    "play" => {
                        if play_button(ui, center, app.playing) {
                            toggle_play(app);
                        }
                    }
                    "next" => {
                        if bar_icon(ui, center, next_icon) {
                            app.skip(1);
                        }
                    }
                    "repeat" => {
                        let one = app.repeat == fastube_core::queue::Repeat::One;
                        let draw: DrawFn = if one { repeat_one_icon } else { repeat_icon };
                        let active = app.repeat != fastube_core::queue::Repeat::Off;
                        if bar_icon_state(ui, center, draw, active, 20.0) {
                            app.cycle_repeat();
                        }
                        state_dot(ui, center, primary(app), active, one);
                    }
                    _ => {}
                }
            }

            // lyrics column: real synced lines (LRCLIB), animated line to
            // line. Sized to read a few lines at once; nothing renders
            // without a track or a result.
            let view = lyric_view(app);
            let lines = match view {
                LyricView::Lines(l) => l,
                LyricView::Hint(h) => {
                    if !h.is_empty() {
                        p.text(
                            egui::pos2(lyr_cx, screen.center().y),
                            egui::Align2::CENTER_CENTER,
                            h,
                            egui::FontId::proportional(14.0),
                            DIM,
                        );
                    }
                    return;
                }
            };
            let pos_f = app
                .audio
                .as_ref()
                .map(|a| a.position().as_secs_f64())
                .unwrap_or(0.0);
            let act = match &lines {
                LyricLines::Synced(s) => s
                    .iter()
                    .enumerate()
                    .rev()
                    .find(|(_, (t, _))| *t <= pos_f)
                    .map(|(i, _)| i)
                    .unwrap_or(0),
                LyricLines::Plain(_) => usize::MAX,
            };
            let anim =
                ctx.animate_value_with_time(egui::Id::unique("fs-lyrics-active"), act as f32, 0.35);
            // tuned by trial to a comfortable karaoke scale (a few lines
            // visible at once, active line clearly dominant)
            let base = 30.0f32;
            let active = 40.0f32;
            let row_h = active * 1.5;
            let scroll = anim.min(lines.len() as f32 - 1.0).max(0.0) * row_h;
            for i in 0..lines.len() {
                let line = lines.line(i);
                let d = (i as f32 - anim).abs();
                let t = (1.0 - (d / 1.8).clamp(0.0, 1.0)).powf(1.6);
                let size = base + (active - base) * t;
                let alpha = (55.0 + 200.0 * t) as u8;
                // keep the active line near 45% of the screen height
                let y = screen.center().y + (i as f32 * row_h - scroll) - row_h * 0.45;
                if y < screen.top() - row_h || y > screen.bottom() + row_h {
                    continue;
                }
                p.text(
                    egui::pos2(lyr_cx, y),
                    egui::Align2::CENTER_CENTER,
                    line,
                    egui::FontId::proportional(size),
                    egui::Color32::from_rgba_unmultiplied(FG.r(), FG.g(), FG.b(), alpha),
                );
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        });
}

// ---------- content ----------

fn content(app: &mut FasTubeApp, ui: &mut egui::Ui) {
    egui::CentralPanel::default()
        .frame(
            egui::Frame::default()
                .fill(egui::Color32::TRANSPARENT)
                .inner_margin(egui::Margin::same(0))
                .stroke(egui::Stroke::NONE),
        )
        .show(ui, |ui| {
            // the window gradient painted in update() shows through
            let rect = ui.max_rect();
            let inner = rect.shrink2(egui::vec2(22.0, 14.0));
            // the ONE authoritative content width: shelves size their cells
            // from this, never from ui.available_width() (ratchets with
            // overflow) or clip_rect (includes these margins)
            let inner_w = inner.width();
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(inner));
            if !app.status.is_empty() {
                ui.label(egui::RichText::new(&app.status).color(DIM).size(12.5));
                ui.add_space(4.0);
            }
            let Some(page) = app.page.clone() else {
                return; // no transient loading strings: the worker result repaints in
            };
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(&mut ui, |ui| match page {
                    Page::Home(shelves) => shelves_view(app, ui, &shelves, inner_w),
                    Page::Explore(shelves) => shelves_view(app, ui, &shelves, inner_w),
                    Page::Library => library_view(app, ui, inner_w),
                    Page::Album(a) => album_view(app, ui, &a),
                    Page::Artist(a) => artist_view(app, ui, &a, inner_w),
                    Page::Search(result) => search_view(app, ui, &result, inner_w),
                });
            let _ = &mut ui;
        });
}

/// Vertical art gradient painted as a 4-vertex colored mesh (egui has no
/// gouraud rect); `darken` dims the tint (sidebar and queue run darker
/// than the content).
fn paint_gradient(p: &egui::Painter, app: &FasTubeApp, rect: egui::Rect, darken: f32) {
    quad_gradient(
        p,
        rect,
        gradient_top(app, darken),
        gradient_top(app, darken),
        BG,
        BG,
    );
}

/// Quad with per-corner colors (nw, ne, sw, se).
fn quad_gradient(
    p: &egui::Painter,
    rect: egui::Rect,
    nw: egui::Color32,
    ne: egui::Color32,
    sw: egui::Color32,
    se: egui::Color32,
) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), nw);
    mesh.colored_vertex(rect.right_top(), ne);
    mesh.colored_vertex(rect.left_bottom(), sw);
    mesh.colored_vertex(rect.right_bottom(), se);
    let i = mesh.vertices.len() as u32;
    mesh.add_triangle(i - 4, i - 3, i - 2);
    mesh.add_triangle(i - 3, i - 1, i - 2);
    p.add(egui::Shape::Mesh(std::sync::Arc::new(mesh)));
}

/// Server-ordered shelves rendered by the shape YouTube picked for them.
/// No app-side reordering: when YouTube moves a row, we move with it.
fn shelves_view(app: &mut FasTubeApp, ui: &mut egui::Ui, shelves: &[Shelf], avail: f32) {
    for shelf in shelves {
        if shelf.items.is_empty() {
            continue;
        }
        render_shelf(app, ui, shelf, avail);
    }
}

/// One shelf: header (eyebrow, title, Play all / arrows) + its shape.
fn render_shelf(app: &mut FasTubeApp, ui: &mut egui::Ui, shelf: &Shelf, avail: f32) {
    if !shelf.eyebrow.is_empty() {
        ui.label(
            egui::RichText::new(shelf.eyebrow.to_uppercase())
                .size(11.5)
                .color(DIM),
        );
        ui.add_space(1.0);
    }
    let key = egui::Id::unique(&shelf.title).with("carousel");
    let per_view = match shelf.kind {
        // three columns x four rows per carousel page, like YouTube
        ShelfKind::SongList => 12,
        ShelfKind::Grid => {
            let card_w = 180.0;
            ((avail / (card_w + 14.0)) as usize).max(1)
        }
        // one row of six video cards; chips and tiles render everything
        ShelfKind::VideoCards => 6,
        ShelfKind::Chips | ShelfKind::Tiles => usize::MAX,
    };

    // header row: title left, controls right
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(&shelf.title)
                .heading()
                .strong()
                .color(FG),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let page = app.carousel.entry(key.value()).or_insert(0);
            let max_start = shelf.items.len().saturating_sub(per_view);
            let arrows = shelf.items.len() > per_view;
            let (fwd, back) = carousel_arrows(ui, arrows);
            if fwd && *page < max_start {
                *page += per_view;
            }
            if back && *page > 0 {
                *page = page.saturating_sub(per_view);
            }
            if shelf.kind == ShelfKind::SongList {
                let play_all = ui
                    .add(
                        egui::Button::new(egui::RichText::new("Play all").size(12.5).color(FG))
                            .fill(PANEL2)
                            .corner_radius(egui::CornerRadius::same(14)),
                    )
                    .clicked();
                if play_all
                    && let Some(first) = shelf.items.iter().find(|c| c.video_id.is_some()).cloned()
                {
                    let context: Vec<SearchCard> = shelf
                        .items
                        .iter()
                        .filter(|c| c.video_id.is_some())
                        .cloned()
                        .collect();
                    app.play_card(&first, context);
                }
            }
        });
    });
    ui.add_space(5.0);

    match shelf.kind {
        ShelfKind::SongList => {
            // budget a generous 96px for the two column gaps: the measured
            // row advance per cell drifts a few px past the set spacing, and
            // a cell that ends even 15px past the viewport pushes its label
            // ellipsis out of the clip (mid-glyph cuts, no dots)
            let cell = (avail - 96.0) / 3.0;
            let items = window_slice(
                &shelf.items,
                app.carousel.get(&key.value()).copied(),
                per_view,
            );
            let tints = grid_tints();
            let mut start = 0usize;
            for group in items.chunks(3) {
                ui.with_layout(egui::Layout::left_to_right(egui::Align::TOP), |ui| {
                    ui.spacing_mut().item_spacing.x = 16.0;
                    // hard clamp: nothing in the row may paint past the
                    // viewport, whatever the effective widget advance is
                    ui.set_max_width(avail);
                    for (ix, card) in group.iter().enumerate() {
                        let tint = tints[(ix + start + shelf.title.len()) % tints.len()];
                        song_row(app, ui, card, tint, cell);
                        // a song_row must never be the row's LAST widget:
                        // egui hands the last child unconstrained width, its
                        // labels stop truncating, and the column bleeds into
                        // whatever edge comes next
                        ui.add_space(1.0);
                    }
                });
                start += group.len();
                ui.add_space(6.0);
            }
        }
        ShelfKind::VideoCards => {
            // 16:9 cards in one paginated row
            let card_w = ((avail - 14.0 * 5.0) / 6.0).min(320.0);
            let items = window_slice(&shelf.items, app.carousel.get(&key.value()).copied(), 6);
            ui.with_layout(egui::Layout::left_to_right(egui::Align::TOP), |ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                ui.set_max_width(avail);
                for card in &items {
                    video_card(app, ui, card, card_w);
                    ui.add_space(1.0);
                }
            });
        }
        ShelfKind::Chips => {
            chips_row(app, ui, &shelf.items);
        }
        ShelfKind::Tiles => {
            // explore quick tiles: three wide buttons with icons
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                for tile in &shelf.items {
                    let (r, resp) =
                        ui.allocate_exact_size(egui::vec2(220.0, 96.0), egui::Sense::click());
                    if resp.hovered() {
                        ui.painter()
                            .rect_filled(r, 12.0, egui::Color32::from_white_alpha(16));
                    }
                    ui.painter().rect_filled(r, 12.0, PANEL2);
                    ui.painter().text(
                        egui::pos2(r.left() + 16.0, r.top() + 22.0),
                        egui::Align2::LEFT_CENTER,
                        "*",
                        egui::FontId::proportional(18.0),
                        DIM,
                    );
                    ui.painter().text(
                        egui::pos2(r.left() + 16.0, r.bottom() - 22.0),
                        egui::Align2::LEFT_CENTER,
                        &tile.title,
                        egui::FontId::proportional(15.0),
                        FG,
                    );
                    if resp.clicked() {
                        open_card(app, tile);
                    }
                }
            });
            ui.add_space(18.0);
        }
        ShelfKind::Grid => {
            let card_w = 180.0;
            let per_row = ((avail / (card_w + 14.0)) as usize).max(1);
            let start = app.carousel.get(&key.value()).copied().unwrap_or(0);
            let items = window_slice(&shelf.items, Some(start), per_row * 2);
            let tints = grid_tints();
            let mut start = 0usize;
            for row in items.chunks(per_row) {
                ui.horizontal(|ui| {
                    for (ix, card) in row.iter().enumerate() {
                        let tint = tints[(ix + start + shelf.title.len()) % tints.len()];
                        card_widget(app, ui, card, tint, card_w);
                    }
                });
                start += row.len();
                ui.add_space(6.0);
            }
        }
    }
    ui.add_space(16.0);
}

/// Wrap-around window over the shelf items starting at `start`.
fn window_slice(items: &[SearchCard], start: Option<usize>, len: usize) -> Vec<SearchCard> {
    if items.is_empty() {
        return Vec::new();
    }
    let len = len.max(1).min(items.len());
    let start = start.unwrap_or(0).min(items.len().saturating_sub(1));
    let mut out = Vec::with_capacity(len);
    for i in 0..len {
        out.push(items[(start + i) % items.len()].clone());
    }
    out
}

fn grid_tints() -> [egui::Color32; 4] {
    [
        egui::Color32::from_rgb(0x3a, 0x2b, 0x3f),
        egui::Color32::from_rgb(0x2b, 0x36, 0x3f),
        egui::Color32::from_rgb(0x40, 0x2e, 0x2b),
        egui::Color32::from_rgb(0x2e, 0x3f, 0x2f),
    ]
}

/// Pair of round chevron buttons; returns (forward, back) clicks.
fn carousel_arrows(ui: &mut egui::Ui, enabled: bool) -> (bool, bool) {
    let mut clicks = (false, false);
    let dim = if enabled {
        DIM
    } else {
        egui::Color32::from_rgba_unmultiplied(120, 120, 130, 90)
    };
    let btn = |ui: &mut egui::Ui, dir: f32, col: egui::Color32| -> bool {
        let (r, resp) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::click());
        if resp.hovered() && enabled {
            ui.painter()
                .circle_filled(r.center(), 14.0, egui::Color32::from_white_alpha(14));
        }
        chevron(
            ui.painter(),
            egui::Rect::from_center_size(r.center(), egui::vec2(12.0, 12.0)),
            col,
            dir > 0.0,
        );
        resp.clicked() && enabled
    };
    clicks.0 = btn(ui, 1.0, dim);
    ui.add_space(2.0);
    clicks.1 = btn(ui, -1.0, dim);
    clicks
}

/// 16:9 video-style card with a play overlay on hover.
fn video_card(app: &mut FasTubeApp, ui: &mut egui::Ui, card: &SearchCard, w: f32) {
    let col_rect =
        egui::Rect::from_min_size(ui.cursor().left_top(), egui::vec2(w, w * 0.5625 + 46.0));
    hover_pill(ui, col_rect);
    let resp = ui
        .vertical(|ui| {
            ui.set_width(w);
            let (rect, art) =
                ui.allocate_exact_size(egui::vec2(w, w * 0.5625), egui::Sense::hover());
            ui.painter()
                .rect_filled(rect, squircle_radius(rect) as f32, PANEL2);
            if let Some(url) = &card.thumbnail {
                app.art(ui, rect, Some(url), 8);
            } else {
                let letter = card.title.chars().next().unwrap_or('#').to_string();
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    letter,
                    egui::FontId::proportional(w * 0.3),
                    FG.gamma_multiply(0.5),
                );
            }
            if art.hovered()
                || ui
                    .input(|i| i.pointer.hover_pos())
                    .is_some_and(|m| col_rect.contains(m))
            {
                // play triangle overlay
                let cx = rect.center().x;
                let cy = rect.center().y;
                let s2 = 16.0f32;
                let tri = vec![
                    egui::pos2(cx - s2 * 0.5, cy - s2 * 0.7),
                    egui::pos2(cx - s2 * 0.5, cy + s2 * 0.7),
                    egui::pos2(cx + s2 * 0.7, cy),
                ];
                ui.painter()
                    .add(egui::Shape::convex_polygon(tri, FG, egui::Stroke::NONE));
            }
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(&card.title)
                        .size(13.0)
                        .strong()
                        .color(FG),
                )
                .truncate(),
            );
            ui.add(
                egui::Label::new(egui::RichText::new(&card.subtitle).size(11.5).color(DIM))
                    .truncate(),
            );
        })
        .response;
    // clicking anywhere on the card opens it
    let resp = ui.interact(
        resp.rect,
        egui::Id::unique(("vcard", &card.title, resp.rect.left() as i32)),
        egui::Sense::click(),
    );
    if resp.clicked() {
        open_card(app, card);
    }
    ui.add_space(8.0);
}

/// Mood / navigation chips: pill buttons with the colored leading bar.
fn chips_row(app: &mut FasTubeApp, ui: &mut egui::Ui, items: &[SearchCard]) {
    let chip_h = 34.0;
    let chip_w = 170.0;
    let per_row = ((ui.available_width() - 40.0) / (chip_w + 10.0)).max(1.0) as usize;
    for group in items.chunks(per_row.max(1)) {
        ui.with_layout(egui::Layout::left_to_right(egui::Align::TOP), |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            for chip in group {
                let (r, resp) =
                    ui.allocate_exact_size(egui::vec2(chip_w, chip_h), egui::Sense::click());
                if resp.hovered() {
                    ui.painter()
                        .rect_filled(r, 8.0, egui::Color32::from_white_alpha(14));
                }
                ui.painter()
                    .rect_filled(r, 8.0, egui::Color32::from_rgb(0x26, 0x26, 0x2a));
                // colored leading bar like YouTube's mood chips
                let h = chip.title.bytes().fold(0x811cu32, |mut h, b| {
                    h ^= b as u32;
                    h.wrapping_mul(0x01000193)
                });
                let bar = egui::Color32::from_rgb(
                    0x30 + (h & 0x7f) as u8,
                    0x50 + ((h >> 7) & 0x6f) as u8,
                    0x60 + ((h >> 14) & 0x6f) as u8,
                );
                ui.painter().rect_filled(
                    egui::Rect::from_min_size(
                        r.left_top() + egui::vec2(2.0, 4.0),
                        egui::vec2(3.5, r.height() - 8.0),
                    ),
                    2.0,
                    bar,
                );
                ui.painter().text(
                    egui::pos2(r.left() + 16.0, r.center().y),
                    egui::Align2::LEFT_CENTER,
                    &chip.title,
                    egui::FontId::proportional(12.5),
                    FG,
                );
                if resp.clicked() {
                    open_card(app, chip);
                }
            }
        });
        ui.add_space(10.0);
    }
    ui.add_space(10.0);
}

/// Library page: filter chips + the playlists grid with a Liked Music tile.
fn library_view(app: &mut FasTubeApp, ui: &mut egui::Ui, avail: f32) {
    if app.library.is_empty() {
        let _ = app.worker.jobs_tx.send(Job::Library);
        // no transient loading strings: the worker result repaints the grid in
    }
    // filter chips row (Playlists active; other tabs land with their data)
    ui.horizontal(|ui| {
        for (label, active) in [
            ("Playlists", true),
            ("Songs", false),
            ("Albums", false),
            ("Artists", false),
            ("Profiles", false),
            ("Podcasts", false),
        ] {
            let (r, _) = ui.allocate_exact_size(egui::vec2(84.0, 30.0), egui::Sense::hover());
            ui.painter().rect_filled(
                r,
                8.0,
                if active {
                    PANEL2
                } else {
                    egui::Color32::from_rgb(0x26, 0x26, 0x2a)
                },
            );
            ui.painter().text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                label,
                egui::FontId::proportional(12.5),
                if active { FG } else { DIM },
            );
        }
    });
    ui.add_space(14.0);

    // grid: Liked Music special tile first, then the playlists
    let card_w = 180.0;
    let per_row = ((avail / (card_w + 14.0)) as usize).max(1);
    let tints = grid_tints();
    // the Liked Music tile leads every grid row layout: build one card list
    // with a synthetic liked entry so the grid code stays single-path
    let liked_card = SearchCard {
        title: "Liked Music".into(),
        subtitle: "Auto playlist".into(),
        video_id: None,
        browse_id: Some("LM".into()),
        playlist_id: None,
        thumbnail: None,
        aspect: None,
        duration: None,
        artist_id: None,
        album_id: None,
    };
    let mut cells: Vec<SearchCard> = vec![liked_card];
    for (id, title, thumb) in &app.library {
        // the Liked tile already leads the grid
        if id == "LM" {
            continue;
        }
        cells.push(SearchCard {
            title: title.clone(),
            subtitle: "Playlist".into(),
            video_id: None,
            browse_id: Some(format!("VL{id}")),
            playlist_id: None,
            thumbnail: if thumb.is_empty() {
                None
            } else {
                Some(thumb.clone())
            },
            aspect: None,
            duration: None,
            artist_id: None,
            album_id: None,
        });
    }
    let mut start = 0usize;
    for row in cells.chunks(per_row) {
        ui.with_layout(egui::Layout::left_to_right(egui::Align::TOP), |ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            for (ix, card) in row.iter().enumerate() {
                if ix == 0 && start == 0 {
                    liked_tile(ui, card_w);
                } else {
                    let tint = tints[(ix + start) % tints.len()];
                    card_widget(app, ui, card, tint, card_w);
                }
            }
        });
        start += row.len();
        ui.add_space(6.0);
    }
}

/// The Liked Music tile: purple-to-pink gradient with a thumbs-up.
fn liked_tile(ui: &mut egui::Ui, w: f32) {
    let resp = ui
        .vertical(|ui| {
            ui.set_width(w);
            let (rect, art) = ui.allocate_exact_size(egui::vec2(w, w), egui::Sense::hover());
            let rad = squircle_radius(rect) as f32;
            quad_gradient(
                ui.painter(),
                rect,
                egui::Color32::from_rgb(0x9d, 0x4d, 0xf0),
                egui::Color32::from_rgb(0xb0, 0x4a, 0xe8),
                egui::Color32::from_rgb(0xe8, 0x4a, 0xc0),
                egui::Color32::from_rgb(0xd8, 0x44, 0xc8),
            );
            if art.hovered() {
                ui.painter().rect_stroke(
                    rect,
                    rad,
                    egui::Stroke::new(1.5, FG),
                    egui::StrokeKind::Inside,
                );
            }
            like_tile_icon(ui.painter(), rect.center(), egui::Color32::WHITE);
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new("Liked Music")
                        .size(13.0)
                        .strong()
                        .color(FG),
                )
                .truncate(),
            );
            ui.add(
                egui::Label::new(egui::RichText::new("Auto playlist").size(11.5).color(DIM))
                    .truncate(),
            );
        })
        .response;
    let resp = ui.interact(
        resp.rect,
        egui::Id::unique("liked-tile"),
        egui::Sense::click(),
    );
    if resp.clicked() {
        // TODO: open the liked songs playlist page
    }
}

/// Filled thumbs-up drawn from two convex shapes, sized to the tile.
fn like_tile_icon(p: &egui::Painter, center: egui::Pos2, c: egui::Color32) {
    let s = 54.0f32;
    let (x0, y0) = (center.x - s / 2.0, center.y - s / 2.0);
    let pt = |fx: f32, fy: f32| egui::pos2(x0 + fx * s, y0 + fy * s);
    // palm block
    let palm = vec![
        pt(0.12, 0.38),
        pt(0.34, 0.38),
        pt(0.34, 0.88),
        pt(0.12, 0.88),
    ];
    p.add(egui::Shape::convex_polygon(palm, c, egui::Stroke::NONE));
    // hand with the raised thumb
    let hand = vec![
        pt(0.38, 0.88),
        pt(0.72, 0.88),
        pt(0.82, 0.62),
        pt(0.9, 0.5),
        pt(0.86, 0.38),
        pt(0.62, 0.38),
        pt(0.62, 0.14),
        pt(0.48, 0.1),
        pt(0.38, 0.3),
    ];
    p.add(egui::Shape::convex_polygon(hand, c, egui::Stroke::NONE));
}

fn shelf_grid(
    app: &mut FasTubeApp,
    ui: &mut egui::Ui,
    title: &str,
    items: &[SearchCard],
    avail: f32,
) {
    if items.is_empty() {
        return;
    }
    ui.label(egui::RichText::new(title).heading().strong().color(FG));
    ui.add_space(4.0);
    let card_w = 180.0;
    let per_row = ((avail / (card_w + 14.0)) as usize).max(1);
    // "Listen again" stretches to dozens of entries; two rows keeps the
    // shelf a glance instead of a wall
    let max_rows = if title == "Listen again" {
        2
    } else {
        usize::MAX
    };
    let tints = [
        egui::Color32::from_rgb(0x3a, 0x2b, 0x3f),
        egui::Color32::from_rgb(0x2b, 0x36, 0x3f),
        egui::Color32::from_rgb(0x40, 0x2e, 0x2b),
        egui::Color32::from_rgb(0x2e, 0x3f, 0x2f),
    ];
    for row in items.chunks(per_row).take(max_rows) {
        ui.horizontal(|ui| {
            ui.set_max_width(avail);
            for (ix, card) in row.iter().enumerate() {
                let tint = tints[(ix + title.len()) % tints.len()];
                card_widget(app, ui, card, tint, card_w);
                ui.add_space(1.0);
            }
        });
        ui.add_space(6.0);
    }
    ui.add_space(14.0);
}

fn card_widget(
    app: &mut FasTubeApp,
    ui: &mut egui::Ui,
    card: &SearchCard,
    tint: egui::Color32,
    w: f32,
) {
    let mut clicked = false;
    let mut art_play = false;
    // pill behind the whole card (art + title + subtitle) on hover
    let col_rect = egui::Rect::from_min_size(ui.cursor().left_top(), egui::vec2(w, w + 58.0));
    hover_pill(ui, col_rect);
    let (resp, title_r) = ui
        .vertical(|ui| {
            ui.set_width(w);
            let (rect, art) = ui.allocate_exact_size(egui::vec2(w, w), egui::Sense::click());
            ui.painter()
                .rect_filled(rect, squircle_radius(rect) as f32, tint);
            if art.clicked() {
                clicked = true;
                // the COVER of a playlist/mix plays it; albums/artists open
                art_play = card.playlist_id.is_some()
                    || card
                        .browse_id
                        .as_deref()
                        .is_some_and(|b| b == "LM" || b.starts_with("VL"));
            }
            if art.hovered() {
                // glow: soft outer ring + bright inner ring over the squircle
                let rad = squircle_radius(rect) as f32;
                ui.painter().rect_stroke(
                    rect.shrink(2.0),
                    rad + 2.0,
                    egui::Stroke::new(3.0, ACCENT.gamma_multiply(0.35)),
                    egui::StrokeKind::Outside,
                );
                ui.painter().rect_stroke(
                    rect,
                    rad,
                    egui::Stroke::new(1.5, ACCENT),
                    egui::StrokeKind::Inside,
                );
            }
            let letter = card.title.chars().next().unwrap_or('#').to_string();
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                letter,
                egui::FontId::proportional(w * 0.35),
                tint.gamma_multiply(2.0),
            );
            if let Some(url) = &card.thumbnail {
                app.art(ui, rect, Some(url), 10);
            }
            // play badge over playlist/mix covers on hover (cover = play)
            let playable = card.playlist_id.is_some()
                || card
                    .browse_id
                    .as_deref()
                    .is_some_and(|b| b == "LM" || b.starts_with("VL"));
            if art.hovered() && playable {
                play_badge(ui, rect);
            }
            ui.add_space(4.0);
            // fixed column width keeps the grid gap even no matter how long
            // a title runs; add_sized pins the label galley to the cell
            let title_r = ui
                .add_sized(
                    egui::vec2(w, 18.0),
                    egui::Label::new(
                        egui::RichText::new(&card.title)
                            .size(13.0)
                            .strong()
                            .color(FG),
                    )
                    .truncate(),
                )
                .rect;
            ui.add_sized(
                egui::vec2(w, 16.0),
                egui::Label::new(egui::RichText::new(&card.subtitle).size(11.5).color(DIM))
                    .truncate(),
            );
            (ui.response(), title_r)
        })
        .inner;
    // title underline + click navigation: hovering a clickable card title
    // underlines it; pressing goes to the album/artist page
    let title_nav = ui.interact(
        title_r,
        egui::Id::unique(("card-title", &card.title, title_r.left() as i32)),
        egui::Sense::click(),
    );
    let title_click = title_nav.clicked() && (card.album_id.is_some() || card.artist_id.is_some());
    if title_nav.hovered() && card.album_id.is_some() {
        let tw = text_w(ui, &card.title, 13.0).min(title_r.width());
        ui.painter().line_segment(
            [
                egui::pos2(title_r.left(), title_r.bottom() + 1.0),
                egui::pos2(title_r.left() + tw, title_r.bottom() + 1.0),
            ],
            egui::Stroke::new(1.0, FG.gamma_multiply(0.45)),
        );
    }
    // cover press on a playlist/mix plays it; title press navigates;
    // everything else opens the page
    if art_play {
        play_collection(app, card);
    } else if title_click {
        if let Some(aid) = &card.album_id {
            let _ = app
                .worker
                .jobs_tx
                .send(Job::Album(aid.clone(), String::new()));
        } else if let Some(aid) = &card.artist_id {
            app.last_artist = Some(aid.clone());
            let _ = app.worker.jobs_tx.send(Job::Artist(aid.clone()));
        }
    } else if resp.clicked() || clicked {
        open_card(app, card);
    }
    ui.add_space(8.0);
}

/// Play a collection cover: mixes/radios via their seed, watch playlists and
/// Liked Music via their playlist id.
fn play_collection(app: &mut FasTubeApp, card: &SearchCard) {
    if card.playlist_id.is_some() {
        start_mix_radio(app, card);
        return;
    }
    if let Some(b) = &card.browse_id {
        let pid = b.strip_prefix("VL").unwrap_or(b).to_string();
        if pid.is_empty() {
            return;
        }
        app.queue.clear();
        app.radio_ids.clear();
        app.radio_pending = true;
        let _ = app.worker.jobs_tx.send(Job::Radio {
            seed: None,
            playlist: Some(pid),
        });
    }
}

fn open_card(app: &mut FasTubeApp, card: &SearchCard) {
    if card.video_id.is_some() {
        let context = context_of(app, card);
        app.play_card(card, context);
    } else if let Some(bid) = &card.browse_id {
        let job = if bid.starts_with("UC") {
            app.last_artist = Some(bid.clone());
            Job::Artist(bid.clone())
        } else {
            Job::Album(bid.clone(), card.subtitle.clone())
        };
        let _ = app.worker.jobs_tx.send(job);
    } else if card.playlist_id.is_some() {
        start_mix_radio(app, card);
    }
}

/// Clicking a mix (no video id, radio playlist id): clear the queue and
/// fetch the mix so its first track starts at the front.
fn start_mix_radio(app: &mut FasTubeApp, card: &SearchCard) {
    let (seed, playlist) = radio_source(card);
    if seed.is_none() && playlist.is_none() {
        return;
    }
    app.queue.clear();
    app.radio_ids.clear();
    app.radio_pending = true;
    let _ = app.worker.jobs_tx.send(Job::Radio { seed, playlist });
}

/// Seed video + playlist id for a radio fetch; mix ids embed their seed
/// video (RDAMVM<Rid>, RDMM<Rid> or RD<Rid>).
fn radio_source(card: &SearchCard) -> (Option<String>, Option<String>) {
    let playlist = card.playlist_id.clone();
    let seed = card.video_id.clone().or_else(|| {
        let p = playlist.as_deref()?;
        ["RDAMVM", "RDMM"]
            .iter()
            .find_map(|pre| p.strip_prefix(pre).map(str::to_owned))
            .or_else(|| {
                p.strip_prefix("RD")
                    .filter(|s| s.len() == 11)
                    .map(str::to_owned)
            })
    });
    (seed, playlist)
}

fn context_of(app: &FasTubeApp, card: &SearchCard) -> Vec<SearchCard> {
    match &app.page {
        Some(Page::Album(a)) => a.tracks.clone(),
        Some(Page::Artist(a)) => a.top_tracks.clone(),
        Some(Page::Search(s)) => s.songs.clone(),
        Some(Page::Home(shelves)) | Some(Page::Explore(shelves)) => shelves
            .iter()
            .flat_map(|s| s.items.iter().filter(|c| c.video_id.is_some()).cloned())
            .collect(),
        Some(Page::Library) => app
            .library
            .iter()
            .map(|(id, title, thumb)| SearchCard {
                title: title.clone(),
                subtitle: "Playlist".into(),
                video_id: None,
                browse_id: Some(format!("VL{id}")),
                playlist_id: None,
                thumbnail: if thumb.is_empty() {
                    None
                } else {
                    Some(thumb.clone())
                },
                aspect: None,
                duration: None,
                artist_id: None,
                album_id: None,
            })
            .collect(),
        None => vec![card.clone()],
    }
}
fn song_row(
    app: &mut FasTubeApp,
    ui: &mut egui::Ui,
    card: &SearchCard,
    tint: egui::Color32,
    w: f32,
) {
    // the row rect is known before layout (fixed 56px height, cell width),
    // so the hover pill can be painted behind the content
    let row_rect = egui::Rect::from_min_size(ui.cursor().left_top(), egui::vec2(w, 56.0));
    hover_pill(ui, row_rect);
    let row_hover = ui
        .input(|i| i.pointer.hover_pos())
        .is_some_and(|m| row_rect.contains(m));
    let (row_resp, title_r, artist_r) = ui
        .horizontal(|ui| {
            ui.set_width(w);
            let (rect, _art) = ui.allocate_exact_size(egui::vec2(56.0, 56.0), egui::Sense::click());
            ui.painter()
                .rect_filled(rect, squircle_radius(rect) as f32, tint);
            if _art.hovered() || row_hover {
                // glow over the art squircle
                let rad = squircle_radius(rect) as f32;
                ui.painter().rect_stroke(
                    rect.shrink(2.0),
                    rad + 2.0,
                    egui::Stroke::new(3.0, ACCENT.gamma_multiply(0.35)),
                    egui::StrokeKind::Outside,
                );
                ui.painter().rect_stroke(
                    rect,
                    rad,
                    egui::Stroke::new(1.5, ACCENT),
                    egui::StrokeKind::Inside,
                );
            }
            let letter = card.title.chars().next().unwrap_or('#').to_string();
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                letter,
                egui::FontId::proportional(20.0),
                tint.gamma_multiply(2.0),
            );
            if let Some(url) = &card.thumbnail {
                app.art(ui, rect, Some(url), 8);
            }
            // hover play badge over the art
            if row_hover {
                play_badge(ui, rect);
            }
            ui.add_space(10.0);
            let (title_r, artist_r) = ui
                .vertical(|ui| {
                    // add_sized pins each label to the cell's text width: a bare
                    // set_width on the child does not clamp the label galley, and
                    // an overflowing row then hard-clips at the panel edge
                    let t = ui
                        .add_sized(
                            egui::vec2(w - 66.0, 18.0),
                            egui::Label::new(
                                egui::RichText::new(&card.title)
                                    .size(13.0)
                                    .strong()
                                    .color(FG),
                            )
                            .truncate(),
                        )
                        .rect;
                    let a = ui
                        .add_sized(
                            egui::vec2(w - 66.0, 16.0),
                            egui::Label::new(
                                egui::RichText::new(&card.subtitle).size(11.5).color(DIM),
                            )
                            .truncate(),
                        )
                        .rect;
                    (t, a)
                })
                .inner;
            (ui.response().rect, title_r, artist_r)
        })
        .inner;
    // clicking anywhere in the row plays it; title and artist zones route to
    // the album / artist pages when the shelf carried their browse ids
    let resp = ui.interact(
        row_resp,
        egui::Id::unique(("song-row", &card.title, row_resp.left() as i32)),
        egui::Sense::click(),
    );
    let title_resp = ui.interact(
        title_r,
        egui::Id::unique(("song-row-title", &card.title, title_r.left() as i32)),
        egui::Sense::click(),
    );
    let artist_resp = ui.interact(
        artist_r,
        egui::Id::unique(("song-row-artist", &card.title, artist_r.left() as i32)),
        egui::Sense::click(),
    );
    // affordance: hovering the title/artist underlines it (these zones
    // navigate to the album/artist page, everything else plays); the line
    // matches the measured text width, never the whole cell
    if title_resp.hovered() && card.album_id.is_some() {
        let w = text_w(ui, &card.title, 13.0).min(title_r.width());
        ui.painter().line_segment(
            [
                egui::pos2(title_r.left(), title_r.bottom() + 1.0),
                egui::pos2(title_r.left() + w, title_r.bottom() + 1.0),
            ],
            egui::Stroke::new(1.0, FG.gamma_multiply(0.45)),
        );
    }
    if artist_resp.hovered() && card.artist_id.is_some() {
        let artist_text = card.subtitle.split(" · ").next().unwrap_or_default();
        let w = text_w(ui, artist_text, 11.5).min(artist_r.width());
        ui.painter().line_segment(
            [
                egui::pos2(artist_r.left(), artist_r.bottom() + 1.0),
                egui::pos2(artist_r.left() + w, artist_r.bottom() + 1.0),
            ],
            egui::Stroke::new(1.0, DIM.gamma_multiply(0.8)),
        );
    }
    let title_click = title_resp.clicked();
    let artist_click = artist_resp.clicked();
    if title_click && let Some(aid) = &card.album_id {
        let _ = app
            .worker
            .jobs_tx
            .send(Job::Album(aid.clone(), String::new()));
        return;
    }
    if artist_click && let Some(aid) = &card.artist_id {
        app.last_artist = Some(aid.clone());
        let _ = app.worker.jobs_tx.send(Job::Artist(aid.clone()));
        return;
    }
    if resp.secondary_clicked() {
        let pos = resp
            .interact_pointer_pos()
            .unwrap_or_else(|| resp.rect.center());
        app.ctx_menu = Some((card.clone(), pos));
        return;
    }
    // right-click song menu (kebab dots removed)
    if resp.secondary_clicked() {
        let pos = resp
            .interact_pointer_pos()
            .unwrap_or_else(|| resp.rect.center());
        app.ctx_menu = Some((card.clone(), pos));
        return;
    }
    if resp.clicked() {
        if card.video_id.is_some() {
            let context = context_of(app, card);
            app.play_card(card, context);
        } else if card.playlist_id.is_some() {
            start_mix_radio(app, card);
        }
    }
}

fn artist_view(
    app: &mut FasTubeApp,
    ui: &mut egui::Ui,
    artist: &fastube_ytm::ArtistPage,
    avail: f32,
) {
    ui.label(
        egui::RichText::new(&artist.name)
            .heading()
            .strong()
            .color(FG),
    );
    let mut sub = String::new();
    if let Some(s) = &artist.subscriber_count {
        sub.push_str(s);
    }
    if let Some(d) = &artist.description {
        if !sub.is_empty() {
            sub.push_str(" - ");
        }
        sub.push_str(d);
    }
    if !sub.is_empty() {
        ui.label(egui::RichText::new(sub).color(DIM));
    }
    ui.add_space(6.0);
    if !artist.top_tracks.is_empty()
        && ui
            .add(
                egui::Button::new(egui::RichText::new("Play").color(BG).strong())
                    .fill(ACCENT)
                    .corner_radius(egui::CornerRadius::same(12)),
            )
            .clicked()
        && let Some(first) = artist.top_tracks.first()
    {
        let context = artist.top_tracks.clone();
        app.play_card(first, context);
    }
    ui.add_space(10.0);
    if !artist.top_tracks.is_empty() {
        ui.label(egui::RichText::new("Songs").heading().strong().color(FG));
        ui.add_space(4.0);
        let tracks = artist.top_tracks.clone();
        for (ix, track) in tracks.iter().enumerate() {
            track_row(app, ui, ix + 1, track, tracks.clone());
        }
        ui.add_space(12.0);
    }
    for (title, items) in [
        ("Albums", &artist.albums),
        ("Singles", &artist.singles),
        ("Videos", &artist.videos),
    ] {
        shelf_grid(app, ui, title, items, avail);
    }
    for (title, items) in &artist.shelves {
        shelf_grid(app, ui, title, items, avail);
    }
}

fn album_view(app: &mut FasTubeApp, ui: &mut egui::Ui, album: &AlbumPage) {
    // ---- header: art, eyebrow, big title, meta, action pills ----
    ui.horizontal(|ui| {
        let thumb = album.thumbnails.first().cloned();
        let (art_r, _) = ui.allocate_exact_size(egui::vec2(144.0, 144.0), egui::Sense::hover());
        ui.painter()
            .rect_filled(art_r, squircle_radius(art_r) as f32, PANEL2);
        if let Some(u) = &thumb {
            app.art(ui, art_r, Some(u), 12);
        }
        ui.add_space(22.0);
        ui.vertical(|ui| {
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new("PLAYLIST")
                    .size(10.5)
                    .strong()
                    .color(DIM),
            );
            ui.label(
                egui::RichText::new(&album.title)
                    .size(34.0)
                    .strong()
                    .color(FG),
            );
            ui.add_space(4.0);
            let mut meta = album.artist.clone();
            if let Some(n) = album.track_count {
                meta.push_str(&format!(" • {n} songs"));
            }
            ui.label(egui::RichText::new(meta).size(12.5).color(DIM));
            if let Some(d) = &album.duration {
                ui.label(egui::RichText::new(d).size(12.0).color(DIM));
            }
            ui.add_space(12.0);
            // ONE header row per the Aeri reference: Play (white, painted
            // triangle), Shuffle, Download, kebab - glass white-alpha fills,
            // find + sort right-aligned on the same line. Radio and Select
            // intentionally absent.
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                // primary action: white pill with a painted play triangle (the
                // default font has no glyph for the box-drawing triangle)
                let play_clicked = {
                    let (r, resp) =
                        ui.allocate_exact_size(egui::vec2(92.0, 34.0), egui::Sense::click());
                    let hot = resp.hovered();
                    ui.painter().rect_filled(
                        r,
                        17.0,
                        if hot { FG.gamma_multiply(0.85) } else { FG },
                    );
                    let tri_c = egui::pos2(r.left() + 24.0, r.center().y);
                    let a = egui::pos2(tri_c.x - 4.0, tri_c.y - 6.5);
                    let b = egui::pos2(tri_c.x - 4.0, tri_c.y + 6.5);
                    let c = egui::pos2(tri_c.x + 7.0, tri_c.y);
                    ui.painter().add(egui::Shape::convex_polygon(
                        vec![a, b, c],
                        BG,
                        egui::Stroke::NONE,
                    ));
                    ui.painter().text(
                        egui::pos2(r.left() + 46.0, r.center().y),
                        egui::Align2::LEFT_CENTER,
                        "Play",
                        egui::FontId::proportional(12.5),
                        BG,
                    );
                    resp.clicked()
                };
                if play_clicked && let Some(first) = album.tracks.first() {
                    let context = album.tracks.clone();
                    app.play_card(first, context);
                }
                let glass_pill = |ui: &mut egui::Ui,
                                  icon: fn(&egui::Painter, egui::Rect, egui::Color32),
                                  label: &str|
                 -> bool {
                    let tw = label.len() as f32 * 7.2;
                    let (r, resp) = ui.allocate_exact_size(
                        egui::vec2(24.0 + 20.0 + tw, 34.0),
                        egui::Sense::click(),
                    );
                    ui.painter().rect_filled(
                        r,
                        17.0,
                        egui::Color32::from_white_alpha(if resp.hovered() { 26 } else { 14 }),
                    );
                    icon(
                        ui.painter(),
                        egui::Rect::from_center_size(
                            egui::pos2(r.left() + 24.0, r.center().y),
                            egui::vec2(16.0, 16.0),
                        ),
                        FG,
                    );
                    ui.painter().text(
                        egui::pos2(r.left() + 40.0, r.center().y),
                        egui::Align2::LEFT_CENTER,
                        label,
                        egui::FontId::proportional(12.5),
                        FG,
                    );
                    resp.clicked()
                };
                if glass_pill(ui, shuffle_icon, "Shuffle") {
                    if !app.shuffle {
                        app.toggle_shuffle();
                    }
                    if let Some(first) = album.tracks.first().cloned() {
                        let context = album.tracks.clone();
                        app.play_card(&first, context);
                    }
                }
                let _ = glass_pill(ui, download_icon, "Download");
                // kebab circle
                let (kr, kresp) =
                    ui.allocate_exact_size(egui::vec2(34.0, 34.0), egui::Sense::click());
                ui.painter().circle_filled(
                    kr.center(),
                    17.0,
                    egui::Color32::from_white_alpha(if kresp.hovered() { 26 } else { 14 }),
                );
                for f in [-0.3f32, 0.0, 0.3] {
                    ui.painter().circle_filled(
                        egui::pos2(kr.center().x, kr.center().y + kr.height() * f),
                        1.6,
                        FG,
                    );
                }
                // find + sort ride the same row, right-aligned; the find box
                // shrinks with the row so it never overlaps the pills when a
                // panel reflows the content narrower
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let labels = ["Sort", "Title", "Duration"];
                    egui::ComboBox::from_id_salt("album-sort")
                        .selected_text(labels[app.sort_mode.min(2) as usize])
                        .width(90.0)
                        .show_ui(ui, |ui| {
                            for (i, l) in labels.iter().enumerate() {
                                ui.selectable_value(&mut app.sort_mode, i as u8, *l);
                            }
                        });
                    let find_w = (ui.available_width() - 200.0).clamp(140.0, 240.0);
                    let (box_r, _) =
                        ui.allocate_exact_size(egui::vec2(find_w, 34.0), egui::Sense::hover());
                    ui.painter()
                        .rect_filled(box_r, 17.0, egui::Color32::from_white_alpha(10));
                    magnifier_icon(
                        ui.painter(),
                        egui::Rect::from_center_size(
                            egui::pos2(box_r.left() + 20.0, box_r.center().y),
                            egui::vec2(14.0, 14.0),
                        ),
                        DIM,
                    );
                    let field_r = egui::Rect::from_min_size(
                        egui::pos2(box_r.left() + 34.0, box_r.top() + 5.0),
                        egui::vec2(find_w - 44.0, 24.0),
                    );
                    let mut field = ui.new_child(egui::UiBuilder::new().max_rect(field_r));
                    field.style_mut().spacing.item_spacing = egui::vec2(0.0, 0.0);
                    field.add(
                        egui::TextEdit::singleline(&mut app.find)
                            .frame(egui::Frame::NONE)
                            .hint_text("Find in this list")
                            .desired_width(field_r.width()),
                    );
                });
            });
        });
    });
    ui.add_space(14.0);
    ui.add_space(10.0);

    // ---- track list ----
    let mut tracks = album.tracks.clone();
    match app.sort_mode {
        1 => tracks.sort_by(|a, b| a.title.cmp(&b.title)),
        2 => tracks.sort_by_key(|t| {
            t.duration
                .as_deref()
                .and_then(duration_secs)
                .unwrap_or(u32::MAX)
        }),
        _ => {}
    }
    let needle = app.find.to_lowercase();
    if !needle.is_empty() {
        tracks.retain(|t| t.title.to_lowercase().contains(&needle));
    }
    for (ix, track) in tracks.iter().enumerate() {
        track_row(app, ui, ix + 1, track, tracks.clone());
    }
}

/// "3:42" to seconds for duration sorting.
fn duration_secs(d: &str) -> Option<u32> {
    let mut total = 0u32;
    for part in d.split(':') {
        let v = part.parse::<u32>().ok()?;
        total = total * 60 + v;
    }
    Some(total)
}

fn search_view(app: &mut FasTubeApp, ui: &mut egui::Ui, result: &SearchResult, avail: f32) {
    if let Some(top) = &result.top {
        ui.label(
            egui::RichText::new("Top result")
                .heading()
                .strong()
                .color(FG),
        );
        ui.add_space(4.0);
        let resp = ui.horizontal(|ui| {
            let (r, art) = ui.allocate_exact_size(egui::vec2(84.0, 84.0), egui::Sense::click());
            ui.painter().rect_filled(r, 10.0, PANEL2);
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new(&top.title)
                        .strong()
                        .size(17.0)
                        .color(FG),
                );
                ui.label(egui::RichText::new(&top.subtitle).color(DIM));
            });
            art
        });
        if resp.response.clicked() {
            open_card(app, top);
        }
        ui.add_space(14.0);
    }
    let sections = [
        ("Songs", result.songs.clone()),
        ("Videos", result.videos.clone()),
        ("Albums", result.albums.clone()),
        ("Artists", result.artists.clone()),
        ("Playlists", result.playlists.clone()),
    ];
    for (title, items) in sections {
        shelf_grid(app, ui, title, &items, avail);
    }
}

fn track_row(
    app: &mut FasTubeApp,
    ui: &mut egui::Ui,
    _index: usize,
    card: &SearchCard,
    context: Vec<SearchCard>,
) {
    let active = app
        .current
        .as_ref()
        .map(|n| n.card.video_id == card.video_id)
        .unwrap_or(false);
    let avail = ui.available_width();
    let row_rect = egui::Rect::from_min_size(ui.cursor().left_top(), egui::vec2(avail, 52.0));
    hover_pill(ui, row_rect);
    let row_hover = ui
        .input(|i| i.pointer.hover_pos())
        .is_some_and(|m| row_rect.contains(m));
    let resp = ui
        .horizontal(|ui| {
            ui.set_min_width(avail);
            // small art tile
            let (art_r, art_resp) =
                ui.allocate_exact_size(egui::vec2(40.0, 40.0), egui::Sense::hover());
            ui.painter()
                .rect_filled(art_r, squircle_radius(art_r) as f32, PANEL2);
            if let Some(url) = &card.thumbnail {
                app.art(ui, art_r, Some(url), 4);
            }
            let _ = art_resp;
            if row_hover {
                play_badge(ui, art_r);
            }
            ui.add_space(10.0);
            // title + artist; clicks route to the album / artist pages
            let (title_r, artist_r) = ui
                .vertical(|ui| {
                    ui.set_min_width(avail * 0.42);
                    let t = ui
                        .add(
                            egui::Label::new(
                                egui::RichText::new(&card.title)
                                    .size(13.5)
                                    .strong()
                                    .color(if active { ACCENT } else { FG }),
                            )
                            .truncate(),
                        )
                        .rect;
                    let artist = card.subtitle.split(" · ").next().unwrap_or_default();
                    let a = if !artist.is_empty() {
                        Some(
                            ui.add(
                                egui::Label::new(egui::RichText::new(artist).size(11.5).color(DIM))
                                    .truncate(),
                            )
                            .rect,
                        )
                    } else {
                        None
                    };
                    (t, a)
                })
                .inner;
            let title_resp = ui.interact(
                title_r,
                egui::Id::unique(("tr-title", &card.title, title_r.left() as i32)),
                egui::Sense::click(),
            );
            if title_resp.hovered() && card.album_id.is_some() {
                let w = text_w(ui, &card.title, 13.5).min(title_r.width());
                ui.painter().line_segment(
                    [
                        egui::pos2(title_r.left(), title_r.bottom() + 1.0),
                        egui::pos2(title_r.left() + w, title_r.bottom() + 1.0),
                    ],
                    egui::Stroke::new(1.0, FG.gamma_multiply(0.45)),
                );
            }
            let artist_resp = artist_r.map(|r| {
                ui.interact(
                    r,
                    egui::Id::unique(("tr-artist", &card.title, r.left() as i32)),
                    egui::Sense::click(),
                )
            });
            if let Some(ar) = &artist_resp
                && ar.hovered()
                && card.artist_id.is_some()
            {
                let artist = card.subtitle.split(" · ").next().unwrap_or_default();
                let w = text_w(ui, artist, 11.5).min(ar.rect.width());
                ui.painter().line_segment(
                    [
                        egui::pos2(ar.rect.left(), ar.rect.bottom() + 1.0),
                        egui::pos2(ar.rect.left() + w, ar.rect.bottom() + 1.0),
                    ],
                    egui::Stroke::new(1.0, DIM.gamma_multiply(0.8)),
                );
            }
            let title_click = title_resp.clicked();
            let artist_click = artist_resp.is_some_and(|r| r.clicked());
            if title_click && let Some(aid) = &card.album_id {
                let _ = app
                    .worker
                    .jobs_tx
                    .send(Job::Album(aid.clone(), String::new()));
                return;
            }
            if artist_click && let Some(aid) = &card.artist_id {
                app.last_artist = Some(aid.clone());
                let _ = app.worker.jobs_tx.send(Job::Artist(aid.clone()));
                return;
            }
            // middle column: album when the subtitle carries it
            let segs: Vec<&str> = card.subtitle.split(" · ").collect();
            if segs.len() > 1 {
                let album_x = avail * 0.52;
                let cur_x = ui.cursor().left();
                ui.add_space((album_x - cur_x).max(8.0));
                ui.vertical(|ui| {
                    ui.set_min_width(avail * 0.28);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(segs[1..].join(" · "))
                                .size(12.0)
                                .color(DIM),
                        )
                        .truncate(),
                    );
                });
            }
            // duration + kebab pinned right
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let kr = egui::Rect::from_center_size(
                    egui::pos2(ui.cursor().right() - 12.0, row_rect.center().y),
                    egui::vec2(20.0, 20.0),
                );
                for f in [-0.28f32, 0.0, 0.28] {
                    ui.painter().circle_filled(
                        egui::pos2(kr.center().x, kr.center().y + kr.height() * f),
                        1.4,
                        DIM,
                    );
                }
                ui.add_space(24.0);
                if let Some(d) = &card.duration {
                    ui.label(egui::RichText::new(d).size(12.0).color(DIM));
                }
            });
        })
        .response;
    let resp = ui.interact(
        resp.rect,
        egui::Id::unique(("track-row", &card.title, resp.rect.left() as i32)),
        egui::Sense::click(),
    );
    if resp.secondary_clicked() {
        let pos = resp
            .interact_pointer_pos()
            .unwrap_or_else(|| resp.rect.center());
        app.ctx_menu = Some((card.clone(), pos));
        return;
    }
    if resp.clicked() {
        app.play_card(card, context);
    }
    ui.add_space(2.0);
}

// ---------- player bar ----------

fn player_bar(app: &mut FasTubeApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    egui::Panel::bottom("playerbar")
        .frame(
            egui::Frame::default()
                .fill(PANEL)
                .inner_margin(egui::Margin::symmetric(0, 0)),
        )
        .resizable(false)
        .exact_size(72.0)
        .show(ui, |ui| {
            ui.set_min_height(72.0);
            let bar_rect = ui.max_rect();
            let y_mid = bar_rect.top() + 38.0;

            // progress line on the top edge, full width, seekable
            let progress = progress_of(app);
            let seek_line = egui::Rect::from_min_size(
                bar_rect.left_top() + egui::vec2(0.0, 1.0),
                egui::vec2(bar_rect.width(), 3.0),
            );
            let resp = ui.interact(
                seek_line,
                egui::Id::unique("seekbar"),
                egui::Sense::click_and_drag(),
            );
            // preview the target while dragging; seek once on release and
            // hold the preview until the engine lands there, so the bar
            // never flashes back to the pre-seek position
            let mut drag_frac: Option<f32> = None;
            if let Some(p) = resp.interact_pointer_pos()
                && resp.dragged()
            {
                drag_frac = Some(((p.x - seek_line.left()) / seek_line.width()).clamp(0.0, 1.0));
            }
            if (resp.drag_stopped() || resp.clicked())
                && let Some(p) = resp.interact_pointer_pos()
                && let Some(n) = &app.current
                && let Some(audio) = &app.audio
            {
                let frac = ((p.x - seek_line.left()) / seek_line.width()).clamp(0.0, 1.0);
                let target = Duration::from_secs_f64(frac as f64 * n.duration.as_secs_f64());
                audio.send(AudioCmd::Seek(target));
                app.seek_target = Some(target);
            }
            let mut fill_w = progress;
            if let Some(frac) = drag_frac {
                fill_w = frac;
            } else if let (Some(target), Some(n)) = (&app.seek_target, &app.current) {
                let near = app.audio.as_ref().is_some_and(|a| {
                    (a.position().as_secs_f64() - target.as_secs_f64()).abs() < 2.0
                });
                if near {
                    app.seek_target = None;
                } else {
                    fill_w = (target.as_secs_f64() / n.duration.as_secs_f64().max(1.0)) as f32;
                }
            }
            ui.painter().rect_filled(seek_line, 1.5, line());
            ui.painter().rect_filled(
                egui::Rect::from_min_size(
                    seek_line.left_top(),
                    egui::vec2(seek_line.width() * fill_w, 3.0),
                ),
                1.5,
                progress_color(app),
            );

            // times flank the transport row: elapsed left of shuffle, total
            // right of repeat
            let pos = app
                .audio
                .as_ref()
                .map(|a| a.position())
                .unwrap_or(Duration::ZERO);
            let cx = bar_rect.center().x;
            ui.painter().text(
                egui::pos2(cx - 108.0, y_mid),
                egui::Align2::RIGHT_CENTER,
                fmt_time(pos),
                egui::FontId::proportional(10.5),
                DIM,
            );
            if let Some(n) = &app.current {
                ui.painter().text(
                    egui::pos2(cx + 108.0, y_mid),
                    egui::Align2::LEFT_CENTER,
                    fmt_time(n.duration),
                    egui::FontId::proportional(10.5),
                    DIM,
                );
            }

            // left: art + meta (card cloned out so art() can borrow app mutably)
            let mut x = bar_rect.left() + 16.0;
            let art =
                egui::Rect::from_center_size(egui::pos2(x + 28.0, y_mid), egui::vec2(56.0, 56.0));
            x += 64.0;
            let np = app.current.as_ref().map(|n| (n.card.clone(), n.duration));
            if let Some((card, _dur)) = &np {
                ui.painter()
                    .rect_filled(art, squircle_radius(art) as f32, PANEL2);
                ui.painter().text(
                    art.center(),
                    egui::Align2::CENTER_CENTER,
                    card.title.chars().next().unwrap_or('#').to_string(),
                    egui::FontId::proportional(22.0),
                    ACCENT.gamma_multiply(1.4),
                );
                app.art(ui, art, card.thumbnail.as_deref(), 8);
                ui.painter().text(
                    egui::pos2(x, y_mid - 12.0),
                    egui::Align2::LEFT_CENTER,
                    &card.title,
                    egui::FontId::proportional(13.5),
                    FG,
                );
                ui.painter().text(
                    egui::pos2(x, y_mid + 8.0),
                    egui::Align2::LEFT_CENTER,
                    &card.subtitle,
                    egui::FontId::proportional(11.5),
                    DIM,
                );
            } else {
                ui.painter()
                    .rect_filled(art, squircle_radius(art) as f32, PANEL2);
                ui.painter().text(
                    egui::pos2(x, y_mid),
                    egui::Align2::LEFT_CENTER,
                    "Nothing playing - search and hit enter",
                    egui::FontId::proportional(12.5),
                    DIM,
                );
            }

            // transport: centered across the whole bar
            let slots = [-78.0f32, -39.0, 0.0, 39.0, 78.0];
            let labels = ["shuffle", "prev", "play", "next", "repeat"];
            for (slot, label) in slots.iter().zip(labels) {
                let center = egui::pos2(cx + slot, y_mid);
                match label {
                    "shuffle" => {
                        if bar_icon_state(ui, center, shuffle_icon, app.shuffle, 20.0) {
                            app.toggle_shuffle();
                        }
                        state_dot(ui, center, primary(app), app.shuffle, false);
                    }
                    "prev" => {
                        if bar_icon(ui, center, prev_icon) {
                            app.skip(-1);
                        }
                    }
                    "play" => {
                        if play_button(ui, center, app.playing) {
                            toggle_play(app);
                        }
                    }
                    "next" => {
                        if bar_icon(ui, center, next_icon) {
                            app.skip(1);
                        }
                    }
                    "repeat" => {
                        let one = app.repeat == fastube_core::queue::Repeat::One;
                        let draw: DrawFn = if one { repeat_one_icon } else { repeat_icon };
                        let active = app.repeat != fastube_core::queue::Repeat::Off;
                        if bar_icon_state(ui, center, draw, active, 20.0) {
                            app.cycle_repeat();
                        }
                        state_dot(ui, center, primary(app), active, one);
                    }
                    _ => {}
                }
            }

            // right cluster: mute, volume track, %, devices, lyrics, queue,
            // fullscreen (compact 22px icon boxes)
            let mut rx = bar_rect.right() - 18.0;
            let fs = bar_icon_at(
                ui,
                egui::Rect::from_center_size(egui::pos2(rx - 11.0, y_mid), egui::vec2(22.0, 22.0)),
                fullscreen_icon,
            );
            rx -= 28.0;
            let qbtn = bar_icon_at(
                ui,
                egui::Rect::from_center_size(egui::pos2(rx - 11.0, y_mid), egui::vec2(22.0, 22.0)),
                queue_icon,
            );
            rx -= 28.0;
            bar_icon_at(
                ui,
                egui::Rect::from_center_size(egui::pos2(rx - 11.0, y_mid), egui::vec2(22.0, 22.0)),
                mic_icon,
            );
            rx -= 28.0;
            bar_icon_at(
                ui,
                egui::Rect::from_center_size(egui::pos2(rx - 11.0, y_mid), egui::vec2(22.0, 22.0)),
                devices_icon,
            );
            rx -= 40.0;
            if fs && app.current.is_some() {
                app.fullscreen = !app.fullscreen;
                if app.fullscreen {
                    // see the F-key path: drop maximize so borderless really
                    // covers the taskbar, remember it for the way back
                    app.fs_was_maximized = ctx.input(|i| i.viewport().maximized).unwrap_or(false);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(app.fullscreen));
            }
            if qbtn {
                app.queue_open = !app.queue_open;
                if app.queue_open {
                    app.panel_last = 1;
                }
            }

            // volume: percent text + slider to its left
            let pct_pos = egui::pos2(rx, y_mid);
            ui.painter().text(
                pct_pos,
                egui::Align2::RIGHT_CENTER,
                format!("{}%", (app.volume * 100.0).round() as i32),
                egui::FontId::proportional(11.5),
                DIM,
            );
            let track_right = pct_pos.x - 26.0;
            let track_left = track_right - 90.0;
            let track = egui::Rect::from_min_max(
                egui::pos2(track_left, y_mid - 2.0),
                egui::pos2(track_right, y_mid + 2.0),
            );
            let vresp = ui.interact(
                track,
                egui::Id::unique("vol"),
                egui::Sense::click_and_drag(),
            );
            ui.painter().rect_filled(track, 2.0, line());
            ui.painter().rect_filled(
                egui::Rect::from_min_size(
                    track.left_top(),
                    egui::vec2(track.width() * app.volume, 4.0),
                ),
                2.0,
                FG,
            );
            if (vresp.dragged() || vresp.clicked())
                && let Some(p) = vresp.interact_pointer_pos()
            {
                app.volume = ((p.x - track.left()) / track.width()).clamp(0.0, 1.0);
                if let Some(audio) = &app.audio {
                    audio.send(AudioCmd::Volume(app.volume));
                }
                if vresp.drag_stopped() {
                    persist_volume(app);
                }
            }
            let mute_r = egui::Rect::from_center_size(
                egui::pos2(track_left - 22.0, y_mid),
                egui::vec2(30.0, 30.0),
            );
            let muted_before = app.volume > 0.0;
            if bar_icon_at(ui, mute_r, move |p, r, c| {
                speaker_icon(p, r, c, muted_before)
            }) {
                let v = if muted_before { 0.0 } else { 0.62 };
                app.volume = v;
                if let Some(audio) = &app.audio {
                    audio.send(AudioCmd::Volume(v));
                }
                persist_volume(app);
            }
        });
}

/// One settings toggle row; flips the flag and persists immediately.
fn toggle_row(ui: &mut egui::Ui, _label: &str, flag: &mut bool) {
    ui.horizontal(|ui| {
        let before = *flag;
        let label = if *flag { "On" } else { "Off" };
        let btn = egui::Button::new(egui::RichText::new(label).size(11.5).color(if *flag {
            BG
        } else {
            FG
        }))
        .fill(if *flag { ACCENT } else { PANEL2 })
        .corner_radius(egui::CornerRadius::same(6));
        if ui.add(btn).clicked() {
            *flag = !*flag;
        }
        ui.label(egui::RichText::new(label).size(12.5).color(FG));
        let _ = before;
    });
}

/// Save the current volume into settings (read-modify-write keeps the
/// other fields the user may already have set).
fn persist_volume(app: &FasTubeApp) {
    let path = worker::settings_path();
    let mut s = fastube_core::Settings::load(&path);
    s.volume = app.volume;
    if let Err(e) = s.save(&path) {
        eprintln!("settings save failed: {e}");
    }
}

/// Progress fill = the primary lightened ~10% (dark covers swallow the raw
/// primary; this keeps the seek line readable on every album).
fn progress_color(app: &FasTubeApp) -> egui::Color32 {
    mix(primary(app), egui::Color32::WHITE, 0.10)
}

fn progress_of(app: &FasTubeApp) -> f32 {
    match (&app.audio, &app.current) {
        (Some(a), Some(n)) if n.duration.as_secs_f64() > 0.0 => {
            (a.position().as_secs_f64() / n.duration.as_secs_f64()).clamp(0.0, 1.0) as f32
        }
        _ => 0.0,
    }
}

fn fmt_time(t: Duration) -> String {
    let s = t.as_secs();
    format!("{}:{:02}", s / 60, s % 60)
}

// ---------- icon helpers ----------

type DrawFn = fn(&egui::Painter, egui::Rect, egui::Color32);

fn icon_button(ui: &mut egui::Ui, size: f32, draw: DrawFn) -> bool {
    icon_button_on(ui, size, true, draw)
}

fn icon_button_on(ui: &mut egui::Ui, size: f32, enabled: bool, draw: DrawFn) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::click());
    let color = if enabled {
        if resp.hovered() { FG } else { DIM }
    } else {
        egui::Color32::from_rgba_unmultiplied(120, 120, 130, 120)
    };
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, 8.0, egui::Color32::from_white_alpha(12));
    }
    if enabled {
        draw(ui.painter(), rect, color);
    }
    resp.clicked() && enabled
}

fn bar_icon(ui: &mut egui::Ui, center: egui::Pos2, draw: DrawFn) -> bool {
    bar_icon_state(ui, center, draw, false, 20.0)
}

/// Dot under shuffle/repeat: primary color, half opacity off, full on;
/// repeat-one shows a 1 instead of the dot.
fn state_dot(ui: &mut egui::Ui, center: egui::Pos2, color: egui::Color32, on: bool, one: bool) {
    let pos = egui::pos2(center.x, center.y + 17.0);
    let alpha = if on { color } else { color.gamma_multiply(0.5) };
    if one {
        ui.painter().text(
            pos,
            egui::Align2::CENTER_CENTER,
            "1",
            egui::FontId::proportional(9.0),
            alpha,
        );
    } else {
        ui.painter().circle_filled(pos, 2.5, alpha);
    }
}

/// Bar icon with an on/off state: active icons glow accent.
fn bar_icon_state(
    ui: &mut egui::Ui,
    center: egui::Pos2,
    draw: impl Fn(&egui::Painter, egui::Rect, egui::Color32),
    active: bool,
    glyph_side: f32,
) -> bool {
    let rect = egui::Rect::from_center_size(center, egui::vec2(32.0, 32.0));
    let id = egui::Id::unique(("baricon", rect.left() as i32, rect.top() as i32));
    let resp = ui.interact(rect, id, egui::Sense::click());
    let color = if active {
        ACCENT
    } else if resp.hovered() {
        FG
    } else {
        DIM
    };
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, 8.0, egui::Color32::from_white_alpha(12));
    }
    draw(
        ui.painter(),
        egui::Rect::from_center_size(rect.center(), egui::vec2(glyph_side, glyph_side)),
        color,
    );
    resp.clicked()
}

fn bar_icon_at(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    draw: impl Fn(&egui::Painter, egui::Rect, egui::Color32),
) -> bool {
    let id = egui::Id::unique(("baricon", rect.left() as i32, rect.top() as i32));
    let resp = ui.interact(rect, id, egui::Sense::click());
    let color = if resp.hovered() { FG } else { DIM };
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, 8.0, egui::Color32::from_white_alpha(12));
    }
    draw(ui.painter(), rect, color);
    resp.clicked()
}

fn play_button(ui: &mut egui::Ui, center: egui::Pos2, playing: bool) -> bool {
    let rect = egui::Rect::from_center_size(center, egui::vec2(38.0, 38.0));
    let resp = ui.interact(rect, egui::Id::unique("playbtn"), egui::Sense::click());
    let p = ui.painter();
    p.circle_filled(rect.center(), 18.0, FG);
    let glyph = BG;
    let sq = egui::Rect::from_center_size(rect.center(), egui::vec2(24.0, 24.0));
    if playing {
        for x0 in [6.0f32, 14.0] {
            let bar = egui::Rect::from_min_size(lx(sq, x0, 4.0), egui::vec2(4.0, 16.0));
            p.rect_filled(bar, 2.0, glyph);
        }
    } else {
        let stroke = egui::Stroke::new(2.0, glyph);
        p.add(egui::Shape::line(
            vec![
                lx(sq, 7.0, 5.0),
                lx(sq, 18.0, 12.0),
                lx(sq, 7.0, 19.0),
                lx(sq, 7.0, 5.0),
            ],
            stroke,
        ));
    }
    resp.clicked()
}

fn hamburger_icon(p: &egui::Painter, r: egui::Rect, c: egui::Color32) {
    let stroke = egui::Stroke::new(2.0, c);
    for f in [0.28, 0.5, 0.72] {
        let y = r.top() + r.height() * f;
        p.line_segment(
            [
                egui::pos2(r.left() + 5.0, y),
                egui::pos2(r.right() - 5.0, y),
            ],
            stroke,
        );
    }
}

fn chevron(p: &egui::Painter, r: egui::Rect, c: egui::Color32, left: bool) {
    let stroke = egui::Stroke::new(2.0, c);
    let cx = r.center().x;
    let cy = r.center().y;
    let d = 4.0;
    let tip_x = if left { cx - 2.0 } else { cx + 2.0 };
    let back_x = if left { cx + 3.0 } else { cx - 3.0 };
    p.line_segment([egui::pos2(back_x, cy - d), egui::pos2(tip_x, cy)], stroke);
    p.line_segment([egui::pos2(tip_x, cy), egui::pos2(back_x, cy + d)], stroke);
}

#[allow(dead_code)]
fn search_icon(p: &egui::Painter, r: egui::Rect, c: egui::Color32) {
    let stroke = egui::Stroke::new(1.8, c);
    let center = egui::pos2(r.left() + 5.5, r.top() + 5.5);
    p.circle_stroke(center, 4.5, stroke);
    p.line_segment(
        [
            egui::pos2(r.right() - 3.0, r.bottom() - 3.0),
            egui::pos2(r.left() + 8.5, r.top() + 8.5),
        ],
        stroke,
    );
}

fn speaker_icon(p: &egui::Painter, r: egui::Rect, c: egui::Color32, on: bool) {
    let stroke = egui::Stroke::new(1.8, c);
    let cx = r.center().x - 3.0;
    let cy = r.center().y;
    let pts = vec![
        egui::pos2(cx - 5.0, cy - 3.0),
        egui::pos2(cx - 1.0, cy - 3.0),
        egui::pos2(cx + 3.5, cy - 7.0),
        egui::pos2(cx + 3.5, cy + 7.0),
        egui::pos2(cx - 1.0, cy + 3.0),
        egui::pos2(cx - 5.0, cy + 3.0),
    ];
    p.add(egui::Shape::convex_polygon(pts, c, egui::Stroke::NONE));
    if on {
        p.line_segment(
            [
                egui::pos2(cx + 7.0, cy - 4.0),
                egui::pos2(cx + 7.0, cy + 4.0),
            ],
            stroke,
        );
    } else {
        p.line_segment(
            [
                egui::pos2(cx + 6.5, cy - 5.0),
                egui::pos2(cx + 12.5, cy + 5.0),
            ],
            stroke,
        );
        p.line_segment(
            [
                egui::pos2(cx + 12.5, cy - 5.0),
                egui::pos2(cx + 6.5, cy + 5.0),
            ],
            stroke,
        );
    }
}

/// Lucide `skip-back`: outlined triangle plus the end bar.
fn prev_icon(p: &egui::Painter, r: egui::Rect, c: egui::Color32) {
    let stroke = egui::Stroke::new(2.0 / 24.0 * r.width(), c);
    p.add(egui::Shape::line(
        vec![lx(r, 19.0, 5.0), lx(r, 19.0, 19.0)],
        stroke,
    ));
    p.add(egui::Shape::line(
        vec![
            lx(r, 5.0, 4.0),
            lx(r, 15.0, 12.0),
            lx(r, 5.0, 20.0),
            lx(r, 5.0, 4.0),
        ],
        stroke,
    ));
}

/// Lucide `skip-forward`: outlined triangle plus the end bar.
fn next_icon(p: &egui::Painter, r: egui::Rect, c: egui::Color32) {
    let stroke = egui::Stroke::new(2.0 / 24.0 * r.width(), c);
    p.add(egui::Shape::line(
        vec![lx(r, 5.0, 5.0), lx(r, 5.0, 19.0)],
        stroke,
    ));
    p.add(egui::Shape::line(
        vec![
            lx(r, 19.0, 4.0),
            lx(r, 9.0, 12.0),
            lx(r, 19.0, 20.0),
            lx(r, 19.0, 4.0),
        ],
        stroke,
    ));
}

/// Lucide `download`: arrow into a tray.
fn download_icon(p: &egui::Painter, r: egui::Rect, c: egui::Color32) {
    let stroke = egui::Stroke::new(2.0 / 24.0 * r.width(), c);
    p.add(egui::Shape::line(
        vec![lx(r, 12.0, 3.0), lx(r, 12.0, 15.0)],
        stroke,
    ));
    p.add(egui::Shape::line(
        vec![lx(r, 7.0, 10.0), lx(r, 12.0, 15.0), lx(r, 17.0, 10.0)],
        stroke,
    ));
    p.add(egui::Shape::line(
        vec![
            lx(r, 21.0, 16.0),
            lx(r, 21.0, 19.0),
            lx(r, 19.0, 21.0),
            lx(r, 5.0, 21.0),
            lx(r, 3.0, 19.0),
            lx(r, 3.0, 16.0),
        ],
        stroke,
    ));
}

fn shuffle_icon(p: &egui::Painter, r: egui::Rect, c: egui::Color32) {
    let stroke = egui::Stroke::new(2.0 / 24.0 * r.width(), c);
    // bottom-left curve sweeping up to the top-right arrow
    p.add(egui::Shape::line(
        vec![
            lx(r, 2.0, 18.0),
            lx(r, 3.4, 18.0),
            lx(r, 6.7, 16.3),
            lx(r, 12.8, 7.7),
            lx(r, 16.1, 6.0),
            lx(r, 22.0, 6.0),
        ],
        stroke,
    ));
    // top-right arrowhead
    p.add(egui::Shape::line(
        vec![lx(r, 18.0, 2.0), lx(r, 22.0, 6.0), lx(r, 18.0, 10.0)],
        stroke,
    ));
    // short stub leaving the bottom-left corner
    p.add(egui::Shape::line(
        vec![lx(r, 2.0, 6.0), lx(r, 3.9, 6.0), lx(r, 7.5, 8.2)],
        stroke,
    ));
    // top-right curve sweeping down to the bottom-right arrow
    p.add(egui::Shape::line(
        vec![
            lx(r, 22.0, 18.0),
            lx(r, 16.1, 18.0),
            lx(r, 12.8, 16.2),
            lx(r, 12.3, 15.4),
        ],
        stroke,
    ));
    // bottom-right arrowhead
    p.add(egui::Shape::line(
        vec![lx(r, 18.0, 14.0), lx(r, 22.0, 18.0), lx(r, 18.0, 22.0)],
        stroke,
    ));
}

/// YTM thumbnails carry a "=wNNN-hNNN..." size segment; ask for 1200px so
/// large surfaces (fullscreen art) stay sharp.
fn hi_res_url(url: &str) -> String {
    if let Some(pos) = url.rfind('=') {
        let seg = &url[pos..];
        if seg.starts_with("=w") && seg.contains("-h") {
            return format!("{}=w1200-h1200", &url[..pos]);
        }
    }
    url.to_owned()
}

/// Color-map key: everything before the size segment, so the 544px original
/// and the 1200px hi-res variant resolve to the same dominant tint.
fn color_key(url: &str) -> String {
    match url.rfind('=') {
        Some(pos) if pos > 0 => url[..pos].to_owned(),
        _ => url.to_owned(),
    }
}

/// Measured pixel width of a label at a given size (underline affordances
/// must match the text, not the whole cell).
fn text_w(ui: &egui::Ui, text: &str, size: f32) -> f32 {
    ui.painter()
        .layout_no_wrap(
            text.to_owned(),
            egui::FontId::proportional(size),
            egui::Color32::WHITE,
        )
        .rect
        .width()
}

/// The right-click song menu (YTM-style): built per card, every action
/// wired to a real backend.
fn draw_ctx_menu(app: &mut FasTubeApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    #[derive(Clone, Copy)]
    enum CtxAction {
        Like,
        Dislike,
        PlayNext,
        AddQueue,
        Radio,
        Album,
        Artist,
        CopyLink,
        Download,
    }
    let Some((card, pos)) = app.ctx_menu.clone() else {
        return;
    };
    let mut items: Vec<(&str, CtxAction)> = Vec::new();
    if card.video_id.is_some() {
        items.push(("Like song", CtxAction::Like));
        items.push(("Dislike song", CtxAction::Dislike));
    }
    items.push(("Play next", CtxAction::PlayNext));
    items.push(("Add to queue", CtxAction::AddQueue));
    if card.video_id.is_some() || card.playlist_id.is_some() {
        items.push(("Start radio", CtxAction::Radio));
    }
    if card.album_id.is_some() {
        items.push(("Go to album", CtxAction::Album));
    }
    if card.artist_id.is_some() {
        items.push(("Go to artist", CtxAction::Artist));
    }
    if card.video_id.is_some() {
        items.push(("Copy link", CtxAction::CopyLink));
        items.push(("Download", CtxAction::Download));
    }
    if items.is_empty() {
        app.ctx_menu = None;
        return;
    }

    let row_h = 30.0;
    let w = 220.0;
    let h = items.len() as f32 * row_h + 12.0;
    let screen = ui.max_rect();
    let mut origin = pos;
    origin.x = origin
        .x
        .min(screen.right() - w - 8.0)
        .max(screen.left() + 8.0);
    origin.y = origin
        .y
        .min(screen.bottom() - h - 8.0)
        .max(screen.top() + 8.0);
    let rect = egui::Rect::from_min_size(origin, egui::vec2(w, h));

    egui::Area::new(egui::Id::unique("ctx-menu"))
        .fixed_pos(rect.left_top())
        .order(egui::Order::Tooltip)
        .show(ctx, |ui| {
            ui.set_clip_rect(rect);
            ui.set_min_size(rect.size());
            let p = ui.painter();
            p.rect_filled(rect, 10.0, PANEL2);
            p.rect_stroke(
                rect,
                10.0,
                egui::Stroke::new(1.0, line()),
                egui::StrokeKind::Inside,
            );
            for (i, (label, action)) in items.iter().enumerate() {
                let ir = egui::Rect::from_min_size(
                    egui::pos2(rect.left() + 6.0, rect.top() + 6.0 + i as f32 * row_h),
                    egui::vec2(w - 12.0, row_h - 4.0),
                );
                let resp = ui.interact(ir, egui::Id::unique(("ctxi", i)), egui::Sense::click());
                if resp.hovered() {
                    p.rect_filled(ir, 7.0, egui::Color32::from_white_alpha(20));
                }
                p.text(
                    egui::pos2(ir.left() + 12.0, ir.center().y),
                    egui::Align2::LEFT_CENTER,
                    *label,
                    egui::FontId::proportional(12.5),
                    FG,
                );
                if resp.clicked() {
                    match action {
                        CtxAction::Like => {
                            if let Some(v) = &card.video_id {
                                let _ = app.worker.jobs_tx.send(Job::Rate {
                                    video: v.clone(),
                                    dislike: false,
                                });
                            }
                        }
                        CtxAction::Dislike => {
                            if let Some(v) = &card.video_id {
                                let _ = app.worker.jobs_tx.send(Job::Rate {
                                    video: v.clone(),
                                    dislike: true,
                                });
                            }
                        }
                        CtxAction::PlayNext => {
                            app.queue.insert(0, card.clone());
                        }
                        CtxAction::AddQueue => {
                            app.queue.push(card.clone());
                        }
                        CtxAction::Radio => start_mix_radio(app, &card),
                        CtxAction::Album => {
                            if let Some(aid) = &card.album_id {
                                let _ = app
                                    .worker
                                    .jobs_tx
                                    .send(Job::Album(aid.clone(), String::new()));
                            }
                        }
                        CtxAction::Artist => {
                            if let Some(aid) = &card.artist_id {
                                app.last_artist = Some(aid.clone());
                                let _ = app.worker.jobs_tx.send(Job::Artist(aid.clone()));
                            }
                        }
                        CtxAction::CopyLink => {
                            if let Some(v) = &card.video_id {
                                ctx.copy_text(format!("https://youtu.be/{v}"));
                            }
                        }
                        CtxAction::Download => {
                            let _ = app.worker.jobs_tx.send(Job::Download(card.clone()));
                        }
                    }
                    app.ctx_menu = None;
                }
            }
        });

    // a primary click anywhere outside the menu closes it
    if ctx.input(|i| i.pointer.primary_clicked()) {
        let inside = ctx
            .input(|i| i.pointer.hover_pos())
            .is_some_and(|p| rect.contains(p));
        if !inside {
            app.ctx_menu = None;
        }
    }
}

/// Dark scrim + white play triangle over an art tile on hover.
fn play_badge(ui: &egui::Ui, r: egui::Rect) {
    let p = ui.painter();
    p.rect_filled(
        r,
        squircle_radius(r) as f32,
        egui::Color32::from_black_alpha(110),
    );
    // nudged ~2px right: optical centering for play triangles
    let c = egui::pos2(r.center().x + 2.0, r.center().y);
    let a = egui::pos2(c.x - 5.0, c.y - 8.0);
    let b = egui::pos2(c.x - 5.0, c.y + 8.0);
    let t = egui::pos2(c.x + 9.0, c.y);
    p.add(egui::Shape::convex_polygon(
        vec![a, b, t],
        FG,
        egui::Stroke::NONE,
    ));
}

/// Lucide `repeat`: rounded loop with two arrowheads.
fn repeat_icon(p: &egui::Painter, r: egui::Rect, c: egui::Color32) {
    let stroke = egui::Stroke::new(2.0 / 24.0 * r.width(), c);
    // top rail: right end, left through the rounded corner, down a bit
    p.add(egui::Shape::line(
        vec![
            lx(r, 17.0, 6.0),
            lx(r, 7.6, 6.0),
            lx(r, 5.2, 7.0),
            lx(r, 3.4, 9.4),
            lx(r, 3.0, 11.0),
        ],
        stroke,
    ));
    // top arrowhead
    p.add(egui::Shape::line(
        vec![lx(r, 17.0, 2.0), lx(r, 21.0, 6.0), lx(r, 17.0, 10.0)],
        stroke,
    ));
    // bottom rail
    p.add(egui::Shape::line(
        vec![
            lx(r, 7.0, 18.0),
            lx(r, 16.4, 18.0),
            lx(r, 18.8, 17.0),
            lx(r, 20.6, 14.6),
            lx(r, 21.0, 13.0),
        ],
        stroke,
    ));
    // bottom arrowhead
    p.add(egui::Shape::line(
        vec![lx(r, 7.0, 22.0), lx(r, 3.0, 18.0), lx(r, 7.0, 14.0)],
        stroke,
    ));
}

/// Lucide `repeat-1`: the loop with a 1 knocked into the middle.
fn repeat_one_icon(p: &egui::Painter, r: egui::Rect, c: egui::Color32) {
    repeat_icon(p, r, c);
    p.text(
        egui::pos2(r.center().x, r.center().y - 0.5),
        egui::Align2::CENTER_CENTER,
        "1",
        egui::FontId::proportional(10.0),
        c,
    );
}

/// Lucide `speaker` for the devices button: box, tweeter dot, woofer ring.
fn devices_icon(p: &egui::Painter, r: egui::Rect, c: egui::Color32) {
    let stroke = egui::Stroke::new(2.0 / 24.0 * r.width(), c);
    // rect x4 y2 w16 h20 rx2
    let body = egui::Rect::from_min_size(
        lx(r, 4.0, 2.0),
        egui::vec2(r.width() * 16.0 / 24.0, r.height() * 20.0 / 24.0),
    );
    p.rect_stroke(
        body,
        2.0 / 24.0 * r.width(),
        stroke,
        egui::StrokeKind::Inside,
    );
    // M12 6h.01 tweeter dot
    p.circle_filled(lx(r, 12.0, 6.0), stroke.width * 0.8, c);
    // circle cx12 cy14 r4 woofer
    p.circle_stroke(lx(r, 12.0, 14.0), 4.0 / 24.0 * r.width(), stroke);
    // M12 14h.01 woofer dot
    p.circle_filled(lx(r, 12.0, 14.0), stroke.width * 0.7, c);
}

/// Lucide `mic-vocal` for the lyrics button: note head, pen nib, flourish.
fn mic_icon(p: &egui::Painter, r: egui::Rect, c: egui::Color32) {
    let stroke = egui::Stroke::new(2.0 / 24.0 * r.width(), c);
    // circle cx16 cy7 r5
    p.circle_stroke(lx(r, 16.0, 7.0), 5.0 / 24.0 * r.width(), stroke);
    // pen: down-left stroke with the rounded nib hook, back up to the head
    p.add(egui::Shape::line(
        vec![
            lx(r, 11.0, 7.6),
            lx(r, 5.1, 15.8),
            lx(r, 5.2, 17.1),
            lx(r, 6.0, 17.9),
            lx(r, 7.2, 18.0),
            lx(r, 15.1, 12.0),
        ],
        stroke,
    ));
    // underline flourish curve
    p.add(egui::Shape::line(
        vec![
            lx(r, 16.5, 21.2),
            lx(r, 14.6, 20.5),
            lx(r, 12.6, 20.1),
            lx(r, 10.4, 20.2),
            lx(r, 8.0, 20.9),
            lx(r, 6.3, 21.2),
            lx(r, 5.4, 20.0),
            lx(r, 5.5, 18.4),
        ],
        stroke,
    ));
}

fn queue_icon(p: &egui::Painter, r: egui::Rect, c: egui::Color32) {
    let stroke = egui::Stroke::new(1.8, c);
    for f in [0.25, 0.5, 0.75] {
        let y = r.top() + r.height() * f;
        let x0 = if f == 0.5 {
            r.left() + 9.0
        } else {
            r.left() + 8.0
        };
        p.line_segment([egui::pos2(x0, y), egui::pos2(r.right() - 5.0, y)], stroke);
        p.circle_filled(egui::pos2(r.left() + 5.5, y), 1.5, c);
    }
}

fn fullscreen_icon(p: &egui::Painter, r: egui::Rect, c: egui::Color32) {
    let stroke = egui::Stroke::new(1.8, c);
    let s = 4.0;
    let m = 5.0;
    let corners = [
        (
            egui::pos2(r.left() + m, r.top() + m + s),
            egui::pos2(r.left() + m, r.top() + m),
            egui::pos2(r.left() + m + s, r.top() + m),
        ),
        (
            egui::pos2(r.right() - m - s, r.top() + m),
            egui::pos2(r.right() - m, r.top() + m),
            egui::pos2(r.right() - m, r.top() + m + s),
        ),
        (
            egui::pos2(r.right() - m, r.bottom() - m - s),
            egui::pos2(r.right() - m, r.bottom() - m),
            egui::pos2(r.right() - m - s, r.bottom() - m),
        ),
        (
            egui::pos2(r.left() + m + s, r.bottom() - m),
            egui::pos2(r.left() + m, r.bottom() - m),
            egui::pos2(r.left() + m, r.bottom() - m - s),
        ),
    ];
    for seg in corners {
        p.line_segment([seg.0, seg.1], stroke);
        p.line_segment([seg.1, seg.2], stroke);
    }
}

// ---------- shell icons (title bar, sidebar, rows) ----------

/// The FasTUBE mark: rounded box, dark purple rim into a purple core,
/// fast glyph \ v / in the middle (painter approximation of design/logo.svg).
fn logo_mark(p: &egui::Painter, r: egui::Rect) {
    // youtube-like super-rounded box, no border; the gradient reads through
    // concentric fills, dark rim to purple core
    let radii = r.height() * 0.42;
    p.rect_filled(r, radii, egui::Color32::from_rgb(0x4a, 0x1f, 0xa0));
    p.rect_filled(
        r.shrink(2.0),
        radii * 0.92,
        egui::Color32::from_rgb(0x6d, 0x2f, 0xd6),
    );
    p.rect_filled(
        r.shrink(4.0),
        radii * 0.84,
        egui::Color32::from_rgb(0x9a, 0x52, 0xff),
    );
    // glyph: \ v / with square ends; slash and triangle share the same
    // height (both span cy-half .. cy+half)
    let g = egui::Stroke::new(r.width() * 0.11, egui::Color32::from_rgb(0xf5, 0xf1, 0xff));
    let cy = r.center().y;
    let half = r.height() * 0.31;
    let lx = r.left() + r.width() * 0.21;
    let rx = r.right() - r.width() * 0.21;
    let tuck = r.width() * 0.10;
    p.line_segment(
        [egui::pos2(lx, cy - half), egui::pos2(lx + tuck, cy + half)],
        g,
    );
    p.line_segment(
        [egui::pos2(rx, cy - half), egui::pos2(rx - tuck, cy + half)],
        g,
    );
    // equilateral triangle: height = slash length = 2*half
    let tri_h = half * 2.0;
    let tri_w = tri_h / 3.0f32.sqrt();
    let cx = r.center().x;
    let tri = vec![
        egui::pos2(cx - tri_w * 0.5, cy - half),
        egui::pos2(cx + tri_w * 0.5, cy - half),
        egui::pos2(cx, cy + half),
    ];
    p.add(egui::Shape::convex_polygon(
        tri,
        egui::Color32::from_rgb(0xf5, 0xf1, 0xff),
        egui::Stroke::NONE,
    ));
}

/// Scale a lucide 24x24 grid point into the icon rect.
fn lx(r: egui::Rect, x: f32, y: f32) -> egui::Pos2 {
    egui::pos2(
        r.left() + x / 24.0 * r.width(),
        r.top() + y / 24.0 * r.height(),
    )
}

/// iOS-style squircle corner radius for an art tile: 18% of the side.
fn squircle_radius(rect: egui::Rect) -> u8 {
    (rect.width().min(rect.height()) * 0.18).clamp(3.0, 34.0) as u8
}

/// Soft hover pill behind a row, painted before its content so the text
/// stays on top. Rect must be known ahead of layout (fixed-height rows).
fn hover_pill(ui: &egui::Ui, rect: egui::Rect) {
    let hovered = ui
        .input(|i| i.pointer.hover_pos())
        .is_some_and(|m| rect.contains(m));
    if hovered {
        // lighten the surface instead of darkening it
        ui.painter()
            .rect_filled(rect, 10.0, egui::Color32::from_white_alpha(16));
    }
}

/// Dominant color of an rgba8 image: sample every 8th pixel, quantize into
/// a coarse hue/sat bucket, and take the most common saturated bucket's
/// average. Grey/white covers fall back to the average of the sample.
fn dominant_color(rgba: &[u8]) -> egui::Color32 {
    let px = rgba.as_chunks::<4>().0;
    let mut buckets: std::collections::HashMap<(u8, u8), (u64, u64, u64, u64)> =
        std::collections::HashMap::new();
    let mut sum = (0u64, 0u64, 0u64, 0u64);
    let mut n = 0u64;
    for (i, p) in px.iter().enumerate() {
        if i % 8 != 0 {
            continue;
        }
        let (r, g, b) = (p[0] as u64, p[1] as u64, p[2] as u64);
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let sat = max.saturating_sub(min);
        // bucket: saturation strength 0-4 x coarse hue 0-5 (rx g and b)
        let hue = if sat < 24 {
            6
        } else if max == r {
            (g.saturating_sub(b) / 60) as u8
        } else if max == g {
            2 + (b.saturating_sub(r) / 60) as u8
        } else {
            4 + (r.saturating_sub(g) / 60) as u8
        };
        let strength = (sat / 48).min(4) as u8;
        let e = buckets.entry((hue, strength)).or_insert((0, 0, 0, 0));
        e.0 += r;
        e.1 += g;
        e.2 += b;
        e.3 += 1;
        sum.0 += r;
        sum.1 += g;
        sum.2 += b;
        n += 1;
    }
    if n == 0 {
        return ACCENT;
    }
    // prefer the most populated strongly-saturated bucket
    let best = buckets
        .iter()
        .filter(|((hue, strength), _)| *hue < 6 && *strength >= 2)
        .max_by_key(|(_, e)| e.3)
        .or_else(|| buckets.iter().max_by_key(|(_, e)| e.3))
        .map(|(_, e)| e);
    let fallback = (sum.0, sum.1, sum.2, n);
    let (r, g, b, count) = best.unwrap_or(&fallback);
    if *count == 0 {
        return ACCENT;
    }
    egui::Color32::from_rgb((r / count) as u8, (g / count) as u8, (b / count) as u8)
}

/// Blend two colors by `t` (0 = a, 1 = b).
fn mix(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    egui::Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

/// The app's current primary: art-sampled while a song plays, brand purple
/// whenever nothing does.
fn primary(app: &FasTubeApp) -> egui::Color32 {
    // the DISPLAYED primary: eased toward the target so song changes sweep
    // the gradient smoothly instead of snapping
    app.display_primary.unwrap_or_else(|| target_primary(app))
}

/// The raw target: art color while playing; idle = the chosen tint or brand
/// purple (never the red accent - that painted the idle gradient red).
fn target_primary(app: &FasTubeApp) -> egui::Color32 {
    if app.current.is_none() {
        return app
            .accent_tint
            .as_deref()
            .and_then(|h| egui::Color32::from_hex(h).ok())
            .unwrap_or(IDLE_TINT);
    }
    app.primary.unwrap_or(IDLE_TINT)
}

/// Vertical gradient from an art-tinted top toward the dark base, used on
/// the content area, sidebar and queue panels.
fn gradient_top(app: &FasTubeApp, darken: f32) -> egui::Color32 {
    let p = primary(app);
    let dimmed = mix(p, BG, 0.72);
    let f = |c: u8| ((c as f32) * (1.0 - darken)) as u8;
    egui::Color32::from_rgb(f(dimmed.r()), f(dimmed.g()), f(dimmed.b()))
}

/// Lucide `house`.
fn home_icon(p: &egui::Painter, r: egui::Rect, c: egui::Color32) {
    let stroke = egui::Stroke::new(2.0 / 24.0 * r.width(), c);
    p.add(egui::Shape::line(
        vec![
            lx(r, 3.0, 10.0),
            lx(r, 3.0, 19.0),
            lx(r, 5.0, 21.0),
            lx(r, 19.0, 21.0),
            lx(r, 21.0, 19.0),
            lx(r, 21.0, 10.0),
            lx(r, 20.3, 8.5),
            lx(r, 13.3, 2.5),
            lx(r, 10.7, 2.5),
            lx(r, 3.7, 8.5),
            lx(r, 3.0, 10.0),
        ],
        stroke,
    ));
    p.add(egui::Shape::line(
        vec![
            lx(r, 15.0, 21.0),
            lx(r, 15.0, 13.0),
            lx(r, 9.0, 13.0),
            lx(r, 9.0, 21.0),
        ],
        stroke,
    ));
}

/// Lucide `compass`.
fn compass_icon(p: &egui::Painter, r: egui::Rect, c: egui::Color32) {
    let stroke = egui::Stroke::new(2.0 / 24.0 * r.width(), c);
    let cxy = egui::pos2(r.center().x, r.center().y);
    let rad = 10.0 / 24.0 * r.width();
    p.circle_stroke(cxy, rad, stroke);
    let poly = vec![
        lx(r, 16.24, 7.76),
        lx(r, 14.12, 14.12),
        lx(r, 7.76, 16.24),
        lx(r, 9.88, 9.88),
    ];
    p.add(egui::Shape::convex_polygon(poly, c, egui::Stroke::NONE));
}

fn arc_points(center: egui::Pos2, radius: f32, a0: f32, a1: f32, n: usize) -> Vec<egui::Pos2> {
    (0..=n)
        .map(|i| {
            let a = a0 + (a1 - a0) * (i as f32 / n as f32);
            egui::pos2(center.x + radius * a.cos(), center.y + radius * a.sin())
        })
        .collect()
}

/// Lucide `refresh-cw`.
fn reload_icon(p: &egui::Painter, r: egui::Rect, c: egui::Color32) {
    let stroke = egui::Stroke::new(2.0 / 24.0 * r.width(), c);
    let cxy = r.center();
    let rad = 9.0 / 24.0 * r.width();
    // top arc from the left edge over the top into the upper right, then
    // the corner stroke and its L-shaped arrowhead
    let mut top = arc_points(
        cxy,
        rad,
        std::f32::consts::PI,
        7.0f32 * std::f32::consts::PI / 4.0,
        20,
    );
    top.push(lx(r, 21.0, 8.0));
    p.add(egui::Shape::line(top, stroke));
    p.add(egui::Shape::line(
        vec![lx(r, 21.0, 3.0), lx(r, 21.0, 8.0), lx(r, 16.0, 8.0)],
        stroke,
    ));
    // bottom arc mirrored: right edge under the bottom into the lower left
    let mut bot = arc_points(cxy, rad, 0.0, 3.0f32 * std::f32::consts::PI / 4.0, 20);
    bot.push(lx(r, 3.0, 16.0));
    p.add(egui::Shape::line(bot, stroke));
    p.add(egui::Shape::line(
        vec![lx(r, 3.0, 21.0), lx(r, 3.0, 16.0), lx(r, 8.0, 16.0)],
        stroke,
    ));
}

/// Lucide `library`: four book spines, the first leaning.
fn library_icon(p: &egui::Painter, r: egui::Rect, c: egui::Color32) {
    let stroke = egui::Stroke::new(2.0 / 24.0 * r.width(), c);
    for (x0, y0, x1, y1) in [
        (16.0f32, 6.0, 20.0, 20.0),
        (12.0, 6.0, 12.0, 20.0),
        (8.0, 8.0, 8.0, 20.0),
        (4.0, 4.0, 4.0, 20.0),
    ] {
        p.line_segment([lx(r, x0, y0), lx(r, x1, y1)], stroke);
    }
}

/// Small music note for queue rows.
fn note_icon(p: &egui::Painter, r: egui::Rect, c: egui::Color32) {
    let stroke = egui::Stroke::new(1.6, c);
    let stem_x = r.right() - r.width() * 0.34;
    let head = egui::pos2(r.left() + r.width() * 0.30, r.bottom() - r.height() * 0.24);
    p.circle_filled(head, r.width() * 0.13, c);
    p.line_segment(
        [
            egui::pos2(head.x + r.width() * 0.12, head.y),
            egui::pos2(stem_x, r.top() + r.height() * 0.2),
        ],
        stroke,
    );
    p.line_segment(
        [
            egui::pos2(stem_x, r.top() + r.height() * 0.2),
            egui::pos2(stem_x, head.y - r.height() * 0.1),
        ],
        stroke,
    );
}

/// Proper magnifier: circle plus a short diagonal handle.
fn magnifier_icon(p: &egui::Painter, r: egui::Rect, c: egui::Color32) {
    let stroke = egui::Stroke::new(1.8, c);
    let lens = egui::pos2(r.left() + r.width() * 0.36, r.top() + r.height() * 0.36);
    p.circle_stroke(lens, r.width() * 0.26, stroke);
    p.line_segment(
        [
            egui::pos2(lens.x + r.width() * 0.18, lens.y + r.width() * 0.18),
            egui::pos2(r.right() - 2.0, r.bottom() - 2.0),
        ],
        stroke,
    );
}

fn win_min_icon(p: &egui::Painter, r: egui::Rect, c: egui::Color32) {
    p.line_segment(
        [
            egui::pos2(r.center().x - 5.0, r.center().y + 1.5),
            egui::pos2(r.center().x + 5.0, r.center().y + 1.5),
        ],
        egui::Stroke::new(1.3, c),
    );
}

/// Lucide `maximize-2` for the windowed state.
fn win_max_icon(p: &egui::Painter, r: egui::Rect, c: egui::Color32) {
    let stroke = egui::Stroke::new(1.3, c);
    p.add(egui::Shape::line(
        vec![lx(r, 15.0, 3.0), lx(r, 21.0, 3.0), lx(r, 21.0, 9.0)],
        stroke,
    ));
    p.add(egui::Shape::line(
        vec![lx(r, 9.0, 21.0), lx(r, 3.0, 21.0), lx(r, 3.0, 15.0)],
        stroke,
    ));
    p.line_segment([lx(r, 21.0, 3.0), lx(r, 14.0, 10.0)], stroke);
    p.line_segment([lx(r, 3.0, 21.0), lx(r, 10.0, 14.0)], stroke);
}

/// Lucide `minimize-2` for the maximized state.
fn win_restore_icon(p: &egui::Painter, r: egui::Rect, c: egui::Color32) {
    let stroke = egui::Stroke::new(1.3, c);
    p.add(egui::Shape::line(
        vec![lx(r, 4.0, 14.0), lx(r, 10.0, 14.0), lx(r, 10.0, 20.0)],
        stroke,
    ));
    p.add(egui::Shape::line(
        vec![lx(r, 20.0, 10.0), lx(r, 14.0, 10.0), lx(r, 14.0, 4.0)],
        stroke,
    ));
    p.line_segment([lx(r, 14.0, 10.0), lx(r, 21.0, 3.0)], stroke);
    p.line_segment([lx(r, 3.0, 21.0), lx(r, 10.0, 14.0)], stroke);
}

/// Lucide `x`.
fn win_close_icon(p: &egui::Painter, r: egui::Rect, c: egui::Color32) {
    let stroke = egui::Stroke::new(1.3, c);
    p.line_segment([lx(r, 18.0, 6.0), lx(r, 6.0, 18.0)], stroke);
    p.line_segment([lx(r, 6.0, 6.0), lx(r, 18.0, 18.0)], stroke);
}

fn main() -> eframe::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1240.0, 780.0])
            .with_min_inner_size([900.0, 560.0])
            .with_title("FasTUBE")
            .with_decorations(false),
        ..Default::default()
    };
    eframe::run_native(
        "fastube",
        options,
        Box::new(|cc| Ok(Box::new(FasTubeApp::new(cc)))),
    )
}
