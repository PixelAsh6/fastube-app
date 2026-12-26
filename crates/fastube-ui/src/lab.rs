//! The design lab's stand-in for the app: what each action does to the
//! sample model, so the lab reacts without audio or a network behind it.
//!
//! Nothing here touches an account. Rating, playlist, download and session
//! actions are accepted and ignored.

use fastube_core::action::{Action, Setting, SettingsPane};
use fastube_core::model::{Model, Page, Toast, ToastAction};
use fastube_core::queue::Repeat;

use crate::shell::{Panel, UiState};

/// Applies one action the UI emitted to the sample model and the UI state.
pub fn apply(model: &mut Model, state: &mut UiState, action: &Action) {
    let player = &mut model.player;
    match action {
        Action::TogglePlay => player.playing = !player.playing,
        Action::Stop => player.playing = false,
        Action::Next => jump(model, 0),
        Action::Previous => {}
        Action::SeekTo(at) => player.position = *at,
        Action::SeekBy(delta) => {
            let length = player.duration.as_secs_f32();
            let at = (player.position.as_secs_f32() + delta).clamp(0.0, length);
            player.position = std::time::Duration::from_secs_f32(at);
        }
        Action::SetVolume(volume) => player.volume = volume.clamp(0.0, 1.0),
        Action::ToggleMute => player.muted = !player.muted,
        Action::ToggleShuffle => player.shuffle = !player.shuffle,
        Action::CycleRepeat => {
            player.repeat = match player.repeat {
                Repeat::Off => Repeat::All,
                Repeat::All => Repeat::One,
                Repeat::One => Repeat::Off,
            };
        }
        Action::SetRepeat(repeat) => player.repeat = *repeat,
        Action::ToggleQueue => state.panel = state.panel.toggle(Panel::Queue),
        Action::ToggleLyrics => state.panel = state.panel.toggle(Panel::Lyrics),
        Action::ClosePanel => state.panel = Panel::None,
        Action::ToggleDevices => state.devices_open = !state.devices_open,
        Action::CloseOverlay => {
            state.devices_open = false;
            state.settings = None;
        }
        Action::OpenSettings(pane) => {
            state.settings = Some(pane.unwrap_or(SettingsPane::Appearance));
        }
        Action::Go(page) => model.nav.page = Some(page.clone()),
        Action::LibraryTab(tab) => model.nav.page = Some(Page::Library(*tab)),
        Action::RunSearch { query } => {
            model.nav.page = Some(Page::Search {
                query: query.clone(),
            })
        }
        Action::TypeSearch(text) => model.search.text = text.clone(),
        Action::PickSuggestion(suggestion) => {
            // A refinement suggestion carries its own query; a song
            // suggestion only names a track, which the lab cannot play.
            let query = suggestion
                .query
                .clone()
                .unwrap_or_else(|| suggestion.text.clone());
            model.search.text = query.clone();
            model.nav.page = Some(Page::Search { query });
        }
        Action::JumpTo(index) => jump(model, *index),
        Action::ClearQueue => {
            model.queue.upcoming.clear();
            model.queue.autoplay_from = 0;
            model.toast = Some(Toast {
                id: 1,
                text: "Queue cleared".into(),
                action: Some(ToastAction::Undo),
            });
        }
        Action::Undo | Action::DismissToast => model.toast = None,
        Action::Set(setting) => match setting {
            Setting::SidebarCollapsed(collapsed) => model.prefs.sidebar_collapsed = *collapsed,
            Setting::Theme(theme) => model.prefs.theme = *theme,
            Setting::ReduceMotion(reduce) => model.perf.reduce_motion = *reduce,
            Setting::ShowIdleBar(show) => model.prefs.show_idle_bar = *show,
            Setting::QueueWidth(width) => model.prefs.queue_width = *width,
            Setting::SidebarWidth(width) => model.prefs.sidebar_width = *width,
            _ => {}
        },
        // Back, forward and reload need a history the lab does not keep.
        Action::Back | Action::Forward | Action::Reload => {}
        _ => {}
    }
}

/// Plays `upcoming[index]` now; the track that was playing goes to the end.
fn jump(model: &mut Model, index: usize) {
    if index >= model.queue.upcoming.len() {
        return;
    }
    let next = model.queue.upcoming.remove(index);
    if let Some(current) = model.player.current.take() {
        model.queue.upcoming.push(current);
    }
    model.player.current = Some(next);
    model.player.position = std::time::Duration::ZERO;
}
