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

    // 5. stop resets everything
    engine.send(AudioCmd::Stop);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(
        engine.position(),
        Duration::ZERO,
        "position not reset on stop"
    );
    println!("stop: position reset ok");

    println!("play_probe: ALL OK");
}
