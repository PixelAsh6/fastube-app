//! The design lab's stand-in for the app: what each action does to the
//! sample model, so the lab reacts without audio or a network behind it.
//!
//! Nothing here touches an account. Rating, playlist and download actions
//! are accepted and ignored. Session actions run a built-in demo session, the
//! way the app will until the relay phase.

use fastube_core::action::{Action, SessionCommand, Setting, SettingsPane};
use fastube_core::model::{
    Device, DeviceKind, DeviceRole, JamMode, JamPermissions, JamStatus, Member, Model, Page, Room,
    Toast, ToastAction,
};
use fastube_core::queue::Repeat;

use crate::shell::{DevicesTab, Panel, UiState};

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
        Action::ToggleDevices => {
            state.devices_open = !state.devices_open;
            // The sound comes first; the room is one click away.
            if state.devices_open {
                state.devices_tab = DevicesTab::Devices;
            }
        }
        Action::CloseOverlay => {
            state.devices_open = false;
            state.jam_qr = false;
            state.settings = None;
            state.menu = None;
            state.dialog = None;
        }
        Action::ToggleFullscreen => state.fullscreen = !state.fullscreen,
        Action::ShowJamQr => state.jam_qr = true,
        Action::HideJamQr => state.jam_qr = false,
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
        Action::SelectOutput(id) => model.devices.active_output = Some(id.clone()),
        Action::Session(command) => {
            let was_out = model.devices.jam.status == JamStatus::Out;
            session(model, command);
            // A room that just opened brings its tab forward, so the QR is in
            // view without another click.
            if was_out && state.devices_open && model.devices.jam.status != JamStatus::Out {
                state.devices_tab = DevicesTab::Listen;
            }
        }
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

/// Runs the built-in demo session: outputs, Connect and Jam change the
/// sample model the way a real session provider would answer.
fn session(model: &mut Model, command: &SessionCommand) {
    let devices = &mut model.devices;
    match command {
        SessionCommand::SetName(name) => devices.jam.your_name = name.clone(),
        SessionCommand::SetJoinCode(code) => {
            let code = code.trim().to_uppercase();
            devices.jam.join_code = code.chars().take(6).collect();
        }
        SessionCommand::Host => {
            // A code from the clock, so two rooms started apart differ.
            let seconds = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |since| since.as_secs());
            let code = format!("{:06X}", seconds.wrapping_mul(2_654_435_761) & 0xFF_FFFF);
            let you = you_member(&devices.jam.your_name, true);
            devices.jam.status = JamStatus::In;
            devices.jam.room = Some(Room {
                invite_url: format!("fastube://jam?c={code}"),
                code,
                is_host: true,
                mode: JamMode::Party,
                permissions: JamPermissions {
                    add_songs: true,
                    control_playback: true,
                },
                members: vec![you],
            });
        }
        SessionCommand::Join(code) => {
            let code = code.trim().to_uppercase();
            devices.jam.join_code = code.clone();
            let you = you_member(&devices.jam.your_name, false);
            devices.jam.status = JamStatus::In;
            devices.jam.room = Some(Room {
                invite_url: format!("fastube://jam?c={code}"),
                code,
                is_host: false,
                mode: JamMode::Party,
                permissions: JamPermissions::default(),
                members: vec![
                    Member {
                        id: "host".into(),
                        name: "Dana".into(),
                        avatar: Some("lab://avatar/dana".into()),
                        is_host: true,
                        is_you: false,
                    },
                    you,
                    Member {
                        id: "guest".into(),
                        name: "Ravi".into(),
                        avatar: Some("lab://avatar/ravi".into()),
                        is_host: false,
                        is_you: false,
                    },
                ],
            });
        }
        SessionCommand::Leave => {
            devices.jam.status = JamStatus::Out;
            devices.jam.room = None;
        }
        SessionCommand::SetMode(mode) => {
            if let Some(room) = devices.jam.room.as_mut() {
                room.mode = *mode;
            }
        }
        SessionCommand::SetPermissions(permissions) => {
            if let Some(room) = devices.jam.room.as_mut() {
                room.permissions = permissions.clone();
            }
        }
        SessionCommand::PlayHere(id) => {
            let known = id == "this-pc" || devices.connect.iter().any(|device| &device.id == id);
            if known {
                for device in &mut devices.connect {
                    device.role = if &device.id == id {
                        DeviceRole::Speaker
                    } else {
                        DeviceRole::Remote
                    };
                }
            }
        }
        SessionCommand::StartPairing => {
            // The demo finds one phone the first time it is asked.
            if devices.connect.iter().all(|device| device.id != "phone2") {
                devices.connect.push(Device {
                    id: "phone2".into(),
                    name: "Pixel 8 Pro".into(),
                    kind: DeviceKind::Phone,
                    role: DeviceRole::Remote,
                    avatar: None,
                });
            }
        }
    }
}

/// The member row that stands for the user.
fn you_member(name: &str, host: bool) -> Member {
    Member {
        id: "me".into(),
        name: if name.trim().is_empty() {
            "You".into()
        } else {
            name.trim().to_owned()
        },
        avatar: Some("lab://avatar/me".into()),
        is_host: host,
        is_you: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fastube_core::model::sample_model;

    #[test]
    fn hosting_and_leaving_a_jam_changes_the_room() {
        let mut model = sample_model();
        let mut state = UiState::default();
        let mut run = |model: &mut Model, command: SessionCommand| {
            apply(model, &mut state, &Action::Session(command));
        };

        run(&mut model, SessionCommand::Leave);
        assert_eq!(model.devices.jam.status, JamStatus::Out);
        assert!(model.devices.jam.room.is_none());

        run(&mut model, SessionCommand::Host);
        assert_eq!(model.devices.jam.status, JamStatus::In);
        let room = model
            .devices
            .jam
            .room
            .as_ref()
            .expect("hosting opens a room");
        assert!(room.is_host);
        assert_eq!(room.code.len(), 6);
        assert_eq!(room.members.len(), 1);
        assert!(room.members[0].is_you);
    }

    #[test]
    fn play_here_moves_the_speaker_role() {
        let mut model = sample_model();
        let mut state = UiState::default();
        let role = |model: &Model, id: &str| {
            model
                .devices
                .connect
                .iter()
                .find(|device| device.id == id)
                .map(|device| device.role)
        };

        apply(
            &mut model,
            &mut state,
            &Action::Session(SessionCommand::PlayHere("watch".into())),
        );
        assert_eq!(role(&model, "watch"), Some(DeviceRole::Speaker));
        assert_eq!(role(&model, "phone"), Some(DeviceRole::Remote));

        apply(
            &mut model,
            &mut state,
            &Action::Session(SessionCommand::PlayHere("this-pc".into())),
        );
        assert_eq!(role(&model, "watch"), Some(DeviceRole::Remote));

        // An id that is not a device changes nothing.
        apply(
            &mut model,
            &mut state,
            &Action::Session(SessionCommand::PlayHere("nope".into())),
        );
        assert_eq!(model.devices.connect.len(), 2);
    }

    #[test]
    fn outputs_and_pairing_update_the_device_lists() {
        let mut model = sample_model();
        let mut state = UiState::default();
        apply(
            &mut model,
            &mut state,
            &Action::SelectOutput("wasapi_headphones".into()),
        );
        assert_eq!(
            model.devices.active_output.as_deref(),
            Some("wasapi_headphones")
        );

        apply(
            &mut model,
            &mut state,
            &Action::Session(SessionCommand::StartPairing),
        );
        assert_eq!(model.devices.connect.len(), 3);
        // Asking again finds nothing new.
        apply(
            &mut model,
            &mut state,
            &Action::Session(SessionCommand::StartPairing),
        );
        assert_eq!(model.devices.connect.len(), 3);
    }
}
