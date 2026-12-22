//! The playback engine: two alternating players on one output device,
//! gapless staging, timed crossfades, loudness normalization and volume.
//! Per-player `set_volume` carries normalization x fade x user volume, so
//! no custom source wrapper is needed. Mono pipeline for now.

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use rodio::buffer::SamplesBuffer;
use rodio::{DeviceSinkBuilder, MixerDeviceSink, Player};

use crate::crossfade::{Crossfade, factors};
use crate::decode::{DecodedTrack, mono_mix};
use crate::error::AudioError;

/// Commands the app sends to the engine thread.
#[derive(Clone, Debug)]
pub enum AudioCmd {
    /// Replace the queue and start playing immediately.
    Play(StagedTrack),
    /// Stage the next track for gapless or crossfade handover.
    StageNext(StagedTrack),
    Pause,
    Resume,
    Stop,
    Volume(f32),
    Seek(Duration),
    Crossfade(Crossfade),
    /// Some(delay) pauses playback when the delay elapses; None cancels.
    /// The timer survives track changes.
    SleepTimer(Option<Duration>),
    /// Loop a segment of the current track; None disables. Reset per Play.
    SetAb(Option<(Duration, Duration)>),
    /// Trim silent lead-in/out when a track starts.
    SkipSilence(bool),
    /// LUFS normalization on/off for tracks started after the change.
    Normalize(bool),
}

/// A track ready for playback: mono samples at their own rate.
#[derive(Clone, Debug)]
pub struct StagedTrack {
    pub samples: Vec<f32>,
    pub sample_rate: u32,
    pub duration: Duration,
    pub loudness_db: Option<f32>,
}

impl StagedTrack {
    pub fn from_decoded(track: &DecodedTrack, loudness_db: Option<f32>) -> Self {
        StagedTrack {
            samples: mono_mix(track),
            sample_rate: track.sample_rate,
            duration: track.duration,
            loudness_db,
        }
    }
}

/// Events the engine emits back.
#[derive(Clone, Debug, PartialEq)]
pub enum AudioEvent {
    TrackStarted,
    /// The crossfade into the staged track began.
    Crossfading,
    TrackEnded,
    Paused,
    Resumed,
    /// The sleep timer elapsed and playback paused.
    SleepFired,
}

/// Sine-tone track generator for tests and probes.
pub fn sine_track(seconds: f32, freq: f32) -> StagedTrack {
    let rate = 48_000u32;
    let n = (rate as f32 * seconds) as usize;
    let samples = (0..n)
        .map(|i| (i as f32 * freq * std::f32::consts::TAU / rate as f32).sin() * 0.3)
        .collect();
    StagedTrack {
        samples,
        sample_rate: rate,
        duration: Duration::from_secs_f32(seconds),
        loudness_db: None,
    }
}

/// Gain toward the -14 LUFS target for a track's measured loudness.
fn norm_gain(loudness_db: Option<f32>) -> f32 {
    crate::Normalization { enabled: true }.gain_for(loudness_db)
}

fn append(player: &Player, track: &StagedTrack) {
    player.append(SamplesBuffer::new(
        std::num::NonZero::new(1).expect("mono channels"),
        std::num::NonZero::new(track.sample_rate.max(1)).expect("nonzero rate"),
        track.samples.clone(),
    ));
}

struct Slot {
    player: Arc<Player>,
    norm: f32,
    loudness_db: Option<f32>,
    started: Instant,
    duration: Duration,
    /// Played time frozen at pause; None while playing.
    paused_at: Option<Duration>,
}

impl Slot {
    fn position(&self) -> Duration {
        let played = self.paused_at.unwrap_or_else(|| self.started.elapsed());
        if self.player.empty() {
            self.duration
        } else {
            played.min(self.duration)
        }
    }
}

struct LoopState {
    crossfade: Crossfade,
    staged: Option<StagedTrack>,
    paused: bool,
    slot_index: u8,
    position: Duration,
    sleep_at: Option<Instant>,
    ab: Option<(Duration, Duration)>,
    skip_silence: bool,
    normalize: bool,
}

pub struct AudioEngine {
    cmd_tx: Sender<AudioCmd>,
    event_rx: Receiver<AudioEvent>,
    state: Arc<Mutex<LoopState>>,
    _device: MixerDeviceSink,
}

impl AudioEngine {
    /// Open the default output and start the control loop.
    pub fn new() -> Result<Self, AudioError> {
        let mut device = DeviceSinkBuilder::open_default_sink()
            .map_err(|e| AudioError::Device(format!("{e}")))?;
        device.log_on_drop(false);
        let players = [
            Arc::new(Player::connect_new(device.mixer())),
            Arc::new(Player::connect_new(device.mixer())),
        ];
        for p in &players {
            p.pause();
        }

        let (cmd_tx, cmd_rx) = channel::<AudioCmd>();
        let (event_tx, event_rx) = channel::<AudioEvent>();
        let state = Arc::new(Mutex::new(LoopState {
            crossfade: Crossfade {
                style: crate::CrossfadeStyle::Smooth,
                duration: Duration::from_secs(4),
            },
            staged: None,
            paused: false,
            slot_index: 0,
            position: Duration::ZERO,
            sleep_at: None,
            ab: None,
            skip_silence: false,
            normalize: true,
        }));

        let loop_state = state.clone();
        std::thread::Builder::new()
            .name("fastube-audio".into())
            .spawn(move || run_loop(players, cmd_rx, event_tx, loop_state))
            .map_err(|e| AudioError::Device(format!("{e}")))?;

        Ok(AudioEngine {
            cmd_tx,
            event_rx,
            state,
            _device: device,
        })
    }

    pub fn send(&self, cmd: AudioCmd) {
        let _ = self.cmd_tx.send(cmd);
    }

    /// Drain pending events (non-blocking).
    pub fn poll_events(&self) -> Vec<AudioEvent> {
        let mut out = Vec::new();
        while let Ok(e) = self.event_rx.try_recv() {
            out.push(e);
        }
        out
    }

    /// Last reported playback position (updated by the loop each tick).
    pub fn position(&self) -> Duration {
        self.state.lock().unwrap().position
    }
}

/// Amplitude floor for silence trimming, roughly -66 dBFS.
const SILENCE_FLOOR: f32 = 5.0e-4;

/// Cut silent lead-in/out so tracks start and end where the music does.
fn trim_silence(track: &StagedTrack) -> StagedTrack {
    let rate = track.sample_rate.max(1) as usize;
    let head = track
        .samples
        .iter()
        .position(|s| s.abs() > SILENCE_FLOOR)
        .unwrap_or(0);
    let tail = track
        .samples
        .iter()
        .rposition(|s| s.abs() > SILENCE_FLOOR)
        .map_or(0, |i| i + 1);
    if head >= tail {
        // fully silent: keep as-is rather than emit an empty track
        return track.clone();
    }
    if head == 0 && tail == track.samples.len() {
        return track.clone();
    }
    StagedTrack {
        duration: Duration::from_secs_f64((tail - head) as f64 / rate as f64),
        samples: track.samples[head..tail].to_vec(),
        sample_rate: track.sample_rate,
        loudness_db: track.loudness_db,
    }
}

fn start_slot(players: &[Arc<Player>; 2], state: &mut LoopState, track: &StagedTrack) -> Slot {
    state.slot_index = state.slot_index.wrapping_add(1);
    let player = players[(state.slot_index % 2) as usize].clone();
    let track = if state.skip_silence {
        trim_silence(track)
    } else {
        track.clone()
    };
    append(&player, &track);
    player.play();
    Slot {
        player,
        norm: if state.normalize {
            norm_gain(track.loudness_db)
        } else {
            1.0
        },
        loudness_db: track.loudness_db,
        started: Instant::now(),
        duration: track.duration,
        paused_at: None,
    }
}

fn run_loop(
    players: [Arc<Player>; 2],
    cmd_rx: Receiver<AudioCmd>,
    event_tx: Sender<AudioEvent>,
    state: Arc<Mutex<LoopState>>,
) {
    let mut current: Option<Slot> = None;
    let mut next: Option<Slot> = None;
    let mut fade: Option<(Instant, Duration)> = None;
    let mut volume = 1.0f32;
    let mut tick = Instant::now();

    loop {
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                AudioCmd::Play(track) => {
                    let mut st = state.lock().unwrap();
                    for p in &players {
                        p.clear();
                        p.pause();
                    }
                    st.ab = None;
                    current = Some(start_slot(&players, &mut st, &track));
                    next = None;
                    fade = None;
                    st.staged = None;
                    st.paused = false;
                    drop(st);
                    let _ = event_tx.send(AudioEvent::TrackStarted);
                }
                AudioCmd::StageNext(track) => state.lock().unwrap().staged = Some(track),
                AudioCmd::Pause => {
                    for p in &players {
                        p.pause();
                    }
                    for slot in current.iter_mut().chain(next.iter_mut()) {
                        slot.paused_at = Some(slot.started.elapsed());
                    }
                    state.lock().unwrap().paused = true;
                    let _ = event_tx.send(AudioEvent::Paused);
                }
                AudioCmd::Resume => {
                    for p in &players {
                        if !p.empty() {
                            p.play();
                        }
                    }
                    for slot in current.iter_mut().chain(next.iter_mut()) {
                        if let Some(at) = slot.paused_at.take() {
                            slot.started = Instant::now() - at;
                        }
                    }
                    state.lock().unwrap().paused = false;
                    let _ = event_tx.send(AudioEvent::Resumed);
                }
                AudioCmd::Stop => {
                    for p in &players {
                        p.clear();
                        p.pause();
                    }
                    let mut st = state.lock().unwrap();
                    current = None;
                    next = None;
                    fade = None;
                    st.staged = None;
                    st.position = Duration::ZERO;
                }
                AudioCmd::Volume(v) => volume = v.clamp(0.0, 1.0),
                AudioCmd::Seek(pos) => {
                    if let Some(slot) = current.as_mut() {
                        let _ = slot.player.try_seek(pos);
                        slot.started = Instant::now() - pos;
                        slot.paused_at = slot.paused_at.map(|_| pos.min(slot.duration));
                    }
                }
                AudioCmd::Crossfade(cf) => state.lock().unwrap().crossfade = cf,
                AudioCmd::SleepTimer(delay) => {
                    state.lock().unwrap().sleep_at = delay.map(|d| Instant::now() + d);
                }
                AudioCmd::SetAb(seg) => state.lock().unwrap().ab = seg,
                AudioCmd::SkipSilence(on) => state.lock().unwrap().skip_silence = on,
                AudioCmd::Normalize(on) => {
                    state.lock().unwrap().normalize = on;
                    // apply immediately to whatever is playing
                    if let Some(cur) = current.as_mut() {
                        cur.norm = if on { norm_gain(cur.loudness_db) } else { 1.0 };
                    }
                }
            }
        }

        let (staged, cf, paused) = {
            let st = state.lock().unwrap();
            (st.staged.clone(), st.crossfade, st.paused)
        };

        // handover trigger: remaining time at or below the fade length
        let remaining = current
            .as_ref()
            .map(|c| c.duration.saturating_sub(c.started.elapsed()));
        let fade_len = if cf.is_off() {
            Duration::from_millis(80)
        } else {
            cf.duration.min(
                current
                    .as_ref()
                    .map(|c| c.duration / 2)
                    .unwrap_or(Duration::ZERO),
            )
        };
        if let (Some(_slot), Some(track)) = (current.as_ref(), staged.clone())
            && remaining.is_some_and(|r| r <= fade_len)
            && next.is_none()
            && !paused
        {
            let mut st = state.lock().unwrap();
            next = Some(start_slot(&players, &mut st, &track));
            fade = Some((Instant::now(), fade_len));
            let _ = event_tx.send(if cf.is_off() {
                AudioEvent::TrackEnded
            } else {
                AudioEvent::Crossfading
            });
            st.staged = None;
        }

        // gains every tick: volume x normalization x fade factor
        if let Some((fade_start, fade_dur)) = fade.as_ref() {
            let progress = fade_start.elapsed().as_secs_f32() / fade_dur.as_secs_f32().max(0.001);
            let (out_g, in_g) = factors(cf.style, progress);
            if let Some(cur) = current.as_ref() {
                cur.player.set_volume(volume * cur.norm * out_g);
            }
            if let Some(n) = next.as_ref() {
                n.player.set_volume(volume * n.norm * in_g);
            }
            if progress >= 1.0 {
                if let Some(cur) = current.take() {
                    cur.player.clear();
                    cur.player.pause();
                }
                if let Some(n) = next.take() {
                    n.player.set_volume(volume * n.norm);
                    current = Some(n);
                }
                fade = None;
                let _ = event_tx.send(AudioEvent::TrackStarted);
            }
        } else if let Some(cur) = current.as_ref() {
            cur.player.set_volume(volume * cur.norm);
        }

        // natural end without a staged track
        if fade.is_none() && next.is_none() && current.as_ref().is_some_and(|c| c.player.empty()) {
            current = None;
            let _ = event_tx.send(AudioEvent::TrackEnded);
        }

        // sleep timer: pause at the deadline, keep position for resume
        let paused_now = {
            let mut st = state.lock().unwrap();
            let due = st
                .sleep_at
                .is_some_and(|at| Instant::now() >= at && !st.paused);
            if due {
                st.sleep_at = None;
                st.paused = true;
            }
            due
        };
        if paused_now {
            for p in &players {
                p.pause();
            }
            for slot in current.iter_mut().chain(next.iter_mut()) {
                slot.paused_at = Some(slot.started.elapsed());
            }
            let _ = event_tx.send(AudioEvent::Paused);
            let _ = event_tx.send(AudioEvent::SleepFired);
        }

        // A-B repeat: jump back to A once past B
        if !paused {
            let ab = state.lock().unwrap().ab;
            let past_b = match (current.as_ref(), ab) {
                (Some(slot), Some((_, b))) => {
                    slot.position() >= b && slot.position() < slot.duration
                }
                _ => false,
            };
            if past_b && let (Some(a), Some(cur)) = (ab.map(|s| s.0), current.as_mut()) {
                let _ = cur.player.try_seek(a);
                cur.started = Instant::now() - a;
                cur.paused_at = cur.paused_at.map(|_| a.min(cur.duration));
            }
        }

        // publish position for the UI
        let pos = current
            .as_ref()
            .map(|c| c.position())
            .unwrap_or(Duration::ZERO);
        state.lock().unwrap().position = pos;

        let elapsed = tick.elapsed();
        if elapsed < Duration::from_millis(40) {
            std::thread::sleep(Duration::from_millis(40) - elapsed);
        }
        tick = Instant::now();
    }
}
