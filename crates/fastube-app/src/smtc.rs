//! Windows System Media Transport Controls: lock screen / hardware media
//! keys / media flyout reflect the engine state; button presses arrive as
//! UiActions on a channel the UI loop drains.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig,
};

/// What the OS media buttons asked the app to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UiAction {
    Play,
    Pause,
    Toggle,
    Next,
    Prev,
}

pub struct Smtc {
    controls: MediaControls,
    pub actions: Receiver<UiAction>,
    /// Metadata currently registered, so unchanged tracks skip a COM call.
    registered: Option<(String, String, Duration, Option<String>)>,
}

impl Smtc {
    /// Attach to a window (HWND as isize from raw-window-handle).
    pub fn create(hwnd: isize) -> Result<Self, souvlaki::Error> {
        let (tx, actions) = channel::<UiAction>();
        let mut controls = MediaControls::new(PlatformConfig {
            display_name: "FasTUBE",
            dbus_name: "fastube",
            hwnd: Some(hwnd as *mut std::ffi::c_void),
        })?;
        controls.attach(move |ev: MediaControlEvent| {
            let action = match ev {
                MediaControlEvent::Play => Some(UiAction::Play),
                MediaControlEvent::Pause => Some(UiAction::Pause),
                MediaControlEvent::Toggle => Some(UiAction::Toggle),
                MediaControlEvent::Next => Some(UiAction::Next),
                MediaControlEvent::Previous => Some(UiAction::Prev),
                _ => None,
            };
            if let Some(action) = action {
                send(&tx, action);
            }
        })?;
        Ok(Smtc {
            controls,
            actions,
            registered: None,
        })
    }

    /// Reflect the current track + playback state into the OS UI.
    pub fn update(
        &mut self,
        title: &str,
        artist: &str,
        duration: Duration,
        position: Duration,
        playing: bool,
        cover_url: Option<&str>,
    ) {
        let key = (
            title.to_owned(),
            artist.to_owned(),
            duration,
            cover_url.map(str::to_owned),
        );
        if self.registered.as_ref() != Some(&key) {
            let _ = self.controls.set_metadata(MediaMetadata {
                title: Some(title),
                artist: Some(artist),
                cover_url,
                duration: Some(duration),
                ..Default::default()
            });
            self.registered = Some(key);
        }
        let progress = Some(MediaPosition(position));
        let _ = self.controls.set_playback(if playing {
            MediaPlayback::Playing { progress }
        } else {
            MediaPlayback::Paused { progress }
        });
    }
}

/// attach's handler runs on a COM thread; a dropped receiver is fine.
fn send(tx: &Sender<UiAction>, action: UiAction) {
    let _ = tx.send(action);
}
