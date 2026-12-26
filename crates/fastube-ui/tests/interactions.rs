//! The devices popover and the panel keys, driven the way a user would:
//! clicks by accessible name, typing, and keys.

mod common;

use common::{Lab, harness, settle};
use egui_kittest::{Harness, kittest::Queryable};
use fastube_core::action::{Action, SessionCommand};
use fastube_core::model::{DeviceRole, JamMode, JamStatus, Model, Room, sample_model};
use fastube_ui::lab;
use fastube_ui::shell::{DevicesTab, Panel, UiState};

const WINDOW: egui::Vec2 = egui::Vec2::new(1200.0, 780.0);
/// Long enough for a hover, a press or a panel to finish animating.
const SETTLED: f32 = 0.6;

/// A lab on the sample model with no room.
fn no_room() -> Lab {
    let mut model = sample_model();
    lab::apply(
        &mut model,
        &mut UiState::default(),
        &Action::Session(SessionCommand::Leave),
    );
    Lab::with(model, UiState::default())
}

type App<'a> = Harness<'a, Lab>;

fn ui<'h>(app: &'h Harness<'_, Lab>) -> &'h UiState {
    app.state().state()
}

fn model<'h>(app: &'h Harness<'_, Lab>) -> &'h Model {
    &app.state().model
}

fn room(app: &App<'_>) -> Room {
    model(app).devices.jam.room.clone().expect("a room")
}

fn role(app: &App<'_>, id: &str) -> Option<DeviceRole> {
    model(app)
        .devices
        .connect
        .iter()
        .find(|device| device.id == id)
        .map(|device| device.role)
}

fn has(app: &App<'_>, label: &str) -> bool {
    app.query_by_label(label).is_some()
}

fn press(app: &mut App<'_>, label: &str) {
    app.get_by_label(label).click();
    settle(app, SETTLED);
}

fn key(app: &mut App<'_>, key: egui::Key) {
    app.key_press(key);
    settle(app, SETTLED);
}

fn click_at(app: &mut App<'_>, pos: egui::Pos2) {
    for pressed in [true, false] {
        app.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::default(),
        });
    }
    settle(app, SETTLED);
}

fn open_popover(app: &mut App<'_>) {
    press(app, "Devices");
    assert!(ui(app).devices_open);
}

fn open_room_tab(app: &mut App<'_>) {
    open_popover(app);
    press(app, "Listen together");
    assert_eq!(ui(app).devices_tab, DevicesTab::Listen);
}

#[test]
fn the_devices_button_opens_the_popover_and_escape_closes_it() {
    let mut app = harness(WINDOW, Lab::new());
    assert!(!ui(&app).devices_open);

    open_popover(&mut app);
    // With a room on, the sound comes first and the room is one tab away.
    assert_eq!(ui(&app).devices_tab, DevicesTab::Devices);
    assert!(has(&app, "Speakers (Realtek(R) Audio)"));
    assert!(has(&app, "realme 10 Pro"));

    key(&mut app, egui::Key::Escape);
    assert!(!ui(&app).devices_open);
}

#[test]
fn clicking_a_device_moves_the_sound_to_it_and_back() {
    let mut app = harness(WINDOW, Lab::new());
    open_popover(&mut app);

    press(&mut app, "realme 10 Pro");
    assert_eq!(role(&app, "phone"), Some(DeviceRole::Speaker));
    assert_eq!(role(&app, "watch"), Some(DeviceRole::Remote));
    // The computer joins the list, as the way back.
    assert!(has(&app, "This PC"));

    // The row that is already playing is not a button.
    app.get_by_label("realme 10 Pro").click();
    settle(&mut app, SETTLED);
    assert_eq!(role(&app, "phone"), Some(DeviceRole::Speaker));

    press(&mut app, "This PC");
    assert_eq!(role(&app, "phone"), Some(DeviceRole::Remote));
    assert_eq!(role(&app, "watch"), Some(DeviceRole::Remote));
    // Nothing else is playing, so the computer needs no row.
    assert!(!has(&app, "This PC"));
}

#[test]
fn picking_an_output_keeps_the_popover_open() {
    let mut app = harness(WINDOW, Lab::new());
    open_popover(&mut app);

    press(&mut app, "Headphones (WH-1000XM4 Stereo)");
    assert_eq!(
        model(&app).devices.active_output.as_deref(),
        Some("wasapi_headphones")
    );
    // Switching outputs is often tried more than once.
    assert!(ui(&app).devices_open);

    press(&mut app, "System default");
    assert_eq!(
        model(&app).devices.active_output.as_deref(),
        Some("wasapi_default")
    );
}

#[test]
fn the_tabs_switch_between_the_sound_and_the_room() {
    let mut app = harness(WINDOW, Lab::new());
    open_popover(&mut app);
    assert!(has(&app, "realme 10 Pro"));

    press(&mut app, "Listen together");
    assert!(has(&app, "Copy link"));
    assert!(!has(&app, "realme 10 Pro"));

    // "Devices" names both the tab and the bar's button. The tab is the
    // higher of the two; the bar's button would close the popover.
    let tab = app
        .get_all_by_label("Devices")
        .min_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
        .expect("the Devices tab");
    tab.click();
    settle(&mut app, SETTLED);
    assert_eq!(ui(&app).devices_tab, DevicesTab::Devices);
    assert!(ui(&app).devices_open);
    assert!(has(&app, "realme 10 Pro"));
}

#[test]
fn a_press_outside_the_popover_closes_it() {
    let mut app = harness(WINDOW, Lab::new());
    open_popover(&mut app);

    click_at(&mut app, egui::pos2(600.0, 400.0));
    assert!(!ui(&app).devices_open);
}

#[test]
fn starting_a_jam_brings_its_tab_forward_and_ending_it_leaves() {
    let mut app = harness(WINDOW, no_room());
    open_popover(&mut app);
    // No room yet: one column, with no tabs.
    assert!(!has(&app, "Listen together"));
    assert!(has(&app, "Start"));

    press(&mut app, "Start");
    assert_eq!(model(&app).devices.jam.status, JamStatus::In);
    let room = room(&app);
    assert!(room.is_host);
    assert_eq!(room.code.len(), 6);
    assert!(ui(&app).devices_open);
    assert_eq!(ui(&app).devices_tab, DevicesTab::Listen);

    press(&mut app, "End jam");
    assert_eq!(model(&app).devices.jam.status, JamStatus::Out);
    assert!(has(&app, "Start"));
}

#[test]
fn the_host_changes_the_mode_and_what_guests_may_do() {
    let mut app = harness(WINDOW, Lab::new());
    open_room_tab(&mut app);
    assert_eq!(room(&app).mode, JamMode::Party);

    // The switch is named after the mode it is in.
    press(&mut app, "Party mode");
    assert_eq!(room(&app).mode, JamMode::Online);
    assert!(has(&app, "Online mode"));

    assert!(room(&app).permissions.add_songs);
    press(&mut app, "Guests can add songs");
    assert!(!room(&app).permissions.add_songs);
    assert!(room(&app).permissions.control_playback);

    press(&mut app, "Guests can control playback");
    assert!(!room(&app).permissions.control_playback);
}

#[test]
fn joining_with_a_code_shows_the_room_as_a_guest() {
    let mut app = harness(WINDOW, no_room());
    open_popover(&mut app);

    let name = app.get_by_label("Your name");
    name.click();
    name.type_text("Sam");
    let code = app.get_by_label("Code");
    code.click();
    code.type_text("ab12cd");
    settle(&mut app, SETTLED);
    // The sample model already named itself; the typing was added to it.
    assert_eq!(model(&app).devices.jam.your_name, "PixelAshSam");
    // The code is kept in capitals, six signs at most.
    assert_eq!(model(&app).devices.jam.join_code, "AB12CD");

    press(&mut app, "Join");
    assert_eq!(model(&app).devices.jam.status, JamStatus::In);
    let joined = room(&app);
    assert!(!joined.is_host);
    assert_eq!(joined.code, "AB12CD");
    assert_eq!(joined.members.len(), 3);
    // A guest decides nothing: the mode is only shown, not a control, and
    // there are no guest toggles.
    assert!(!has(&app, "Party mode"));
    assert!(!has(&app, "Guests can add songs"));

    press(&mut app, "Leave jam");
    assert_eq!(model(&app).devices.jam.status, JamStatus::Out);
}

#[test]
fn the_qr_grows_to_the_window_and_comes_back() {
    let mut app = harness(WINDOW, Lab::new());
    open_room_tab(&mut app);

    press(&mut app, "Show the QR code full size");
    assert!(ui(&app).jam_qr);
    assert!(ui(&app).devices_open);

    // While the QR covers the window, Escape only puts it away.
    key(&mut app, egui::Key::Escape);
    assert!(!ui(&app).jam_qr);
    assert!(ui(&app).devices_open);

    // So does a click anywhere.
    press(&mut app, "Show the QR code full size");
    assert!(ui(&app).jam_qr);
    click_at(&mut app, egui::pos2(60.0, 300.0));
    assert!(!ui(&app).jam_qr);
    assert!(ui(&app).devices_open);
}

#[test]
fn q_and_l_swap_the_right_panel() {
    let mut app = harness(WINDOW, Lab::new());
    assert_eq!(ui(&app).panel, Panel::None);

    key(&mut app, egui::Key::Q);
    assert_eq!(ui(&app).panel, Panel::Queue);

    key(&mut app, egui::Key::L);
    assert_eq!(ui(&app).panel, Panel::Lyrics);

    // The same key again closes it.
    key(&mut app, egui::Key::L);
    assert_eq!(ui(&app).panel, Panel::None);

    key(&mut app, egui::Key::L);
    key(&mut app, egui::Key::Q);
    assert_eq!(ui(&app).panel, Panel::Queue);

    key(&mut app, egui::Key::Escape);
    assert_eq!(ui(&app).panel, Panel::None);
}

#[test]
fn a_click_on_a_queue_row_plays_it() {
    let mut app = harness(WINDOW, Lab::new());
    key(&mut app, egui::Key::Q);
    let first = model(&app).queue.upcoming[0].title.clone();
    assert_ne!(
        model(&app)
            .player
            .current
            .as_ref()
            .map(|t| t.title.as_str()),
        Some(first.as_str())
    );

    // The page lists the same song; the row in the panel is the one on the right.
    let row = app
        .get_all_by_label(&first)
        .max_by(|a, b| a.rect().left().total_cmp(&b.rect().left()))
        .expect("the queue row");
    row.click();
    settle(&mut app, SETTLED);
    assert_eq!(
        model(&app)
            .player
            .current
            .as_ref()
            .map(|t| t.title.as_str()),
        Some(first.as_str())
    );
}

#[test]
fn space_the_control_arrows_d_and_f_do_what_the_bar_does() {
    let mut app = harness(WINDOW, Lab::new());
    let playing = model(&app).player.playing;
    key(&mut app, egui::Key::Space);
    assert_eq!(model(&app).player.playing, !playing);

    let volume = model(&app).player.volume;
    app.key_press_modifiers(egui::Modifiers::CTRL, egui::Key::ArrowUp);
    settle(&mut app, SETTLED);
    assert!((model(&app).player.volume - (volume + 0.05)).abs() < 0.001);
    app.key_press_modifiers(egui::Modifiers::CTRL, egui::Key::ArrowDown);
    settle(&mut app, SETTLED);
    assert!((model(&app).player.volume - volume).abs() < 0.001);

    // Ctrl+Right plays the next track up.
    let next = model(&app).queue.upcoming[0].title.clone();
    app.key_press_modifiers(egui::Modifiers::CTRL, egui::Key::ArrowRight);
    settle(&mut app, SETTLED);
    assert_eq!(
        model(&app)
            .player
            .current
            .as_ref()
            .map(|t| t.title.as_str()),
        Some(next.as_str())
    );

    key(&mut app, egui::Key::D);
    assert!(ui(&app).devices_open);
    key(&mut app, egui::Key::Escape);
    assert!(!ui(&app).devices_open);

    key(&mut app, egui::Key::F);
    assert!(ui(&app).fullscreen);
    key(&mut app, egui::Key::Escape);
    assert!(!ui(&app).fullscreen);
    key(&mut app, egui::Key::F);
    key(&mut app, egui::Key::F);
    assert!(!ui(&app).fullscreen);
}

#[test]
fn in_a_text_field_the_shortcut_keys_keep_their_usual_meaning() {
    let mut app = harness(WINDOW, no_room());
    open_popover(&mut app);
    let name = app.get_by_label("Your name");
    name.click();
    settle(&mut app, SETTLED);

    let playing = model(&app).player.playing;
    app.key_press_modifiers(egui::Modifiers::CTRL, egui::Key::ArrowLeft);
    // A space arrives as typed text, the way the keyboard sends it. Ctrl and
    // the left arrow had just moved the cursor back by one word, so the
    // space lands inside the name.
    app.get_by_label("Your name").type_text(" ");
    key(&mut app, egui::Key::Q);
    key(&mut app, egui::Key::F);
    assert_eq!(model(&app).player.playing, playing);
    assert_eq!(ui(&app).panel, Panel::None);
    assert!(!ui(&app).fullscreen);
    assert!(ui(&app).devices_open);
    assert!(model(&app).devices.jam.your_name.contains(' '));
}
