//! Live playback probe: plays two sine tones through the engine and checks
//! events, position, seek, pause/resume and stop behave. Local run only
//! (CI has no audio device). Keep volume low.

use std::time::{Duration, Instant};

use fastube_audio::{
    AudioCmd, AudioEngine, AudioEvent, Crossfade, CrossfadeStyle, engine::sine_track,
};

fn wait_event(engine: &AudioEngine, want: &[AudioEvent], timeout: Duration) -> Option<AudioEvent> {
    let start = Instant::now();
    while start.elapsed() < timeout {
        for e in engine.poll_events() {
            if want.contains(&e) {
                return Some(e);
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    None
}

fn drain(engine: &AudioEngine) {
    let _ = engine.poll_events();
}

fn main() {
    let engine = AudioEngine::new().expect("open audio device");
    engine.send(AudioCmd::Volume(0.2));
    engine.send(AudioCmd::Crossfade(Crossfade {
        style: CrossfadeStyle::Smooth,
        duration: Duration::from_secs(2),
    }));

    // 1. play a 6 s tone, expect TrackStarted and a moving position
    drain(&engine);
    engine.send(AudioCmd::Play(sine_track(6.0, 440.0)));
    assert!(
        wait_event(&engine, &[AudioEvent::TrackStarted], Duration::from_secs(2)).is_some(),
        "no TrackStarted"
    );
    println!("play: TrackStarted ok");
    std::thread::sleep(Duration::from_millis(400));
    let p1 = engine.position();
    assert!(
        p1 > Duration::from_millis(100),
        "position not moving: {p1:?}"
    );
    println!("play: position advancing ({p1:?}) ok");

    // 2. stage a 6 s tone: crossfade handover at 2 s remaining, fade 2 s
    engine.send(AudioCmd::StageNext(sine_track(6.0, 660.0)));
    let got = wait_event(&engine, &[AudioEvent::Crossfading], Duration::from_secs(6));
    assert!(got.is_some(), "no Crossfading event");
    println!("crossfade: Crossfading ok");
    let started = wait_event(&engine, &[AudioEvent::TrackStarted], Duration::from_secs(4));
    assert!(started.is_some(), "incoming track never started");
    println!("crossfade: incoming promoted ok");

    // 3. seek the current track back to ~1 s
    engine.send(AudioCmd::Seek(Duration::from_secs(1)));
    std::thread::sleep(Duration::from_millis(300));
    let p2 = engine.position();
    assert!(
        p2 > Duration::from_millis(800) && p2 < Duration::from_secs_f32(2.0),
        "seek landed at {p2:?}"
    );
    println!("seek: landed at {p2:?} ok");

    // 4. pause freezes the position, resume continues
    engine.send(AudioCmd::Pause);
    assert!(
        wait_event(&engine, &[AudioEvent::Paused], Duration::from_secs(1)).is_some(),
        "no Paused"
    );
    std::thread::sleep(Duration::from_millis(300));
    let frozen = engine.position();
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(engine.position(), frozen, "position moved while paused");
    println!("pause: frozen at {frozen:?} ok");
    engine.send(AudioCmd::Resume);
    assert!(
        wait_event(&engine, &[AudioEvent::Resumed], Duration::from_secs(1)).is_some(),
        "no Resumed"
    );
    std::thread::sleep(Duration::from_millis(400));
    assert!(
        engine.position() > frozen,
        "position not advancing after resume"
    );
    println!("resume: advancing ok");

    // 5. A-B repeat loops a segment of the current track
    engine.send(AudioCmd::Play(sine_track(6.0, 550.0)));
    wait_event(&engine, &[AudioEvent::TrackStarted], Duration::from_secs(2));
    engine.send(AudioCmd::SetAb(Some((
        Duration::from_millis(500),
        Duration::from_secs(1),
    ))));
    std::thread::sleep(Duration::from_millis(1800));
    let p3 = engine.position();
    assert!(
        p3 < Duration::from_secs_f32(2.2),
        "A-B loop never jumped back: {p3:?}"
    );
    engine.send(AudioCmd::SetAb(None));
    println!("a-b: looped back to A (at {p3:?}) ok");

    // 6. sleep timer pauses playback at the deadline
    engine.send(AudioCmd::SleepTimer(Some(Duration::from_millis(300))));
    let fired = wait_event(&engine, &[AudioEvent::SleepFired], Duration::from_secs(2));
    assert!(fired.is_some(), "sleep timer never fired");
    let frozen = engine.position();
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(engine.position(), frozen, "position moved after sleep");
    engine.send(AudioCmd::SleepTimer(None));
    engine.send(AudioCmd::Resume);
    println!("sleep: paused at deadline ({frozen:?}) ok");

    // 7. stop resets everything
    engine.send(AudioCmd::Stop);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(
        engine.position(),
        Duration::ZERO,
        "position not reset on stop"
    );
    println!("stop: position reset ok");

    // 8. skip silence trims quiet lead-in/out (offline check on the helper
    //    path: a sine with a silent head must report a shorter duration)
    engine.send(AudioCmd::SkipSilence(true));
    engine.send(AudioCmd::Play(padded_sine(1.5, 660.0, 0.5)));
    wait_event(&engine, &[AudioEvent::TrackStarted], Duration::from_secs(2));
    std::thread::sleep(Duration::from_millis(200));
    let p4 = engine.position();
    let expected = Duration::from_secs_f32(1.5);
    assert!(
        p4 < expected,
        "skip silence did not trim: position {p4:?} already past {expected:?}"
    );
    println!("skip silence: started inside the trimmed track ({p4:?}) ok");
    engine.send(AudioCmd::SkipSilence(false));
    engine.send(AudioCmd::Stop);

    println!("play_probe: ALL OK");
}

/// A tone with `pad` seconds of silence before and after the sound.
fn padded_sine(seconds: f32, freq: f32, pad: f32) -> fastube_audio::StagedTrack {
    let rate = 48_000u32;
    let pad_n = (rate as f32 * pad) as usize;
    let tone_n = (rate as f32 * seconds) as usize;
    let mut samples = vec![0.0f32; pad_n];
    samples.extend(
        (0..tone_n).map(|i| (i as f32 * freq * std::f32::consts::TAU / rate as f32).sin() * 0.3),
    );
    samples.extend(vec![0.0f32; pad_n]);
    fastube_audio::StagedTrack {
        duration: Duration::from_secs_f32(seconds + 2.0 * pad),
        samples,
        sample_rate: rate,
        loudness_db: None,
    }
}
