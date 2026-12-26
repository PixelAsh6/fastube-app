//! The devices popover behind the speaker icon in the player bar: where this
//! computer's sound comes out, the user's other devices, and listening
//! together. It draws from the model and asks for actions; the app carries
//! them out.

use std::sync::Arc;

use egui::{Color32, Id, Rect, Sense, Ui, UiBuilder};
use fastube_core::action::{Action, SessionCommand};
use fastube_core::model::{DeviceKind, DeviceRole, JamMode, JamStatus, OutputDevice};

use super::shell::{DevicesTab, Geometry, Pass};
use crate::icons::{self, Icon};
use crate::layout::size;
use crate::text;
use crate::theme::{BUTTON_HOVER, Cx, HOVER, INPUT, PRESSED, Role, mix};
use crate::widgets;

/// Space between the popover's edge and its content.
const PAD: f32 = 16.0;

/// Height of the tabs that lead the popover while a jam runs, and the space
/// under them.
const TABS_H: f32 = 32.0;
const TABS_GAP: f32 = 14.0;

/// What the listen-together tab needs around its QR, for a host: the tabs,
/// the heading, the code row, the mode switch, the caption, one row of
/// members, the two guest toggles and the way out.
const LISTEN_AROUND: f32 = 322.0;
/// The two guest toggles, which only the host sees, and the height of one.
const TOGGLES_H: f32 = 64.0;
const TOGGLE_ROW: f32 = 32.0;

/// Draws the popover while it is open: its bottom edge on the player bar's
/// top edge, its right edge 12 points inside the window. A press outside it
/// closes it; Escape is handled by the shell's shortcuts. While a jam runs,
/// the state's tab says which half is shown.
pub(crate) fn popover(ui: &mut Ui, p: &mut Pass, g: &Geometry) {
    let ctx = ui.ctx().clone();
    // The seek line runs along the bar's top edge, so the popover sits on it
    // and none of the page is spent on a gap.
    let anchor = egui::pos2(g.window.right() - 12.0, g.window.bottom() - g.bar_h);
    let room = (anchor.y - (g.window.top() + size::TITLE_H + 8.0) - 2.0 * PAD).max(120.0);
    let pal = p.cx.palette;
    let running = p.model.devices.jam.status != JamStatus::Out;
    let height_key = if running {
        Some(p.state.devices_tab)
    } else {
        None
    };
    // The tab is UI state; it is read here, changed by a click, and written
    // back once the popover is drawn.
    let mut tab = p.state.devices_tab;
    // The popover is as tall as its content. When that is more than `room`,
    // it scrolls inside it. The height is known only once drawn, so this
    // frame goes by the previous one; and the scrolling case gets a fixed
    // height, so it never depends on the popover's own size last frame.
    let tall = ctx
        .data_mut(|data| data.get_temp::<f32>(height_id(height_key)))
        .is_some_and(|height| height > room);
    let area = egui::Area::new(Id::unique("devices-popover"))
        .order(egui::Order::Foreground)
        .pivot(egui::Align2::RIGHT_BOTTOM)
        .fixed_pos(anchor)
        .sense(Sense::click())
        .show(&ctx, |ui| {
            ui.set_width(size::POPOVER_W);
            ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
            egui::Frame::NONE
                .inner_margin(egui::Margin::same(PAD as i8))
                .fill(pal.menu)
                .corner_radius(size::MENU_RADIUS)
                .shadow(egui::epaint::Shadow {
                    offset: [0, 12],
                    blur: 28,
                    spread: 0,
                    color: Color32::from_black_alpha(110),
                })
                .show(ui, |ui| {
                    if tall {
                        egui::ScrollArea::vertical()
                            .id_salt("devices-scroll")
                            .min_scrolled_height(room)
                            .max_height(room)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                text::scrolling(ui);
                                body(ui, p, &mut tab, room)
                            });
                    } else {
                        body(ui, p, &mut tab, room);
                    }
                })
        });

    p.state.devices_tab = tab;

    let rect = area.response.rect;
    let close = ctx.input(|i| {
        i.pointer.any_pressed()
            && i.pointer
                .latest_pos()
                .is_some_and(|pos| !rect.contains(pos))
    });
    // While the room's QR covers the window, a click out there belongs to
    // that view, not to this popover.
    if close && !p.state.jam_qr {
        p.actions.push(Action::CloseOverlay);
    }
}

/// The room's QR over the whole window, with its code large enough to read
/// from a phone across the room. A click anywhere, or Escape, returns to the
/// popover.
pub(crate) fn jam_qr(ui: &mut Ui, p: &mut Pass, g: &Geometry) {
    let ctx = ui.ctx().clone();
    let cx = p.cx;
    let pal = cx.palette;
    let Some(room) = p.model.devices.jam.room.as_ref() else {
        p.actions.push(Action::HideJamQr);
        return;
    };
    let window = g.window;
    let shown = egui::Area::new(Id::unique("jam-qr"))
        .order(egui::Order::Foreground)
        .fixed_pos(window.min)
        .sense(Sense::click())
        .show(&ctx, |ui| {
            ui.set_max_size(window.size());
            let backdrop = ui.allocate_rect(window, Sense::click());
            ui.painter()
                .rect_filled(window, 0.0, Color32::from_black_alpha(214));

            let side = (window.width() - 200.0)
                .min(window.height() - 300.0)
                .clamp(160.0, 520.0);
            let tile = Rect::from_center_size(
                window.center() - egui::vec2(0.0, 44.0),
                egui::vec2(side, side),
            );
            ui.painter().rect_filled(tile, 24, Color32::WHITE);
            qr_code(ui, tile, &room.invite_url);

            let centre_x = window.center().x;
            let text_w = window.width() - 40.0;
            text::line_centred(
                ui,
                Role::PageTitle,
                &room.code,
                pal.text,
                egui::pos2(centre_x, tile.bottom() + 34.0),
                text_w,
            );
            text::line_centred(
                ui,
                Role::Body,
                "Scan to join, or share the link.",
                pal.dim,
                egui::pos2(centre_x, tile.bottom() + 68.0),
                text_w,
            );
            let copy_w = widgets::pill_width(ui, "Copy link", true);
            let copy = Rect::from_min_size(
                egui::pos2(centre_x - copy_w / 2.0, tile.bottom() + 86.0),
                egui::vec2(copy_w, 34.0),
            );
            let copied = widgets::pill_at(
                ui,
                &cx,
                copy,
                "copy",
                "Copy link",
                Some(Icon::Copy),
                widgets::Fill::Glass,
            )
            .clicked();
            text::line_centred(
                ui,
                Role::Small,
                "Click anywhere, or press Escape, to go back",
                pal.faint,
                // Over the page, not over the dimmed player bar.
                egui::pos2(centre_x, window.bottom() - g.bar_h - 24.0),
                text_w,
            );
            (backdrop.clicked(), copied)
        })
        .inner;
    if shown.1 {
        p.actions.push(Action::CopyText(room.invite_url.clone()));
    }
    if shown.0 {
        p.actions.push(Action::HideJamQr);
    }
}

fn body(ui: &mut Ui, p: &mut Pass, tab: &mut DevicesTab, available: f32) {
    let cx = p.cx;
    let origin = ui.cursor().min;
    let left = origin.x;
    let right = left + size::POPOVER_W - 2.0 * PAD;
    let mut y = origin.y;

    // While a room is running or being joined, the popover has two halves:
    // the sound and the devices on one, the room on the other.
    let running = p.model.devices.jam.status != JamStatus::Out;
    let key = if running { Some(*tab) } else { None };
    let y = if running {
        let tabs = row_at(left, right - left, y, TABS_H);
        if let Some(next) = widgets::segmented(
            ui,
            &cx,
            tabs,
            "devices-tabs",
            ("Devices", "Listen together"),
            usize::from(*tab == DevicesTab::Listen),
        ) {
            *tab = if next == 1 {
                DevicesTab::Listen
            } else {
                DevicesTab::Devices
            };
        }
        y += TABS_H + TABS_GAP;
        match *tab {
            DevicesTab::Devices => {
                let y = outputs(ui, p, left, right, y);
                let y = section_gap(ui, &cx, left, right, y, false);
                devices(ui, p, left, right, y)
            }
            DevicesTab::Listen => jam_card(ui, p, left, right, y, available),
        }
    } else {
        // No room: one column, and listening together comes last.
        let y = outputs(ui, p, left, right, y);
        let y = section_gap(ui, &cx, left, right, y, false);
        let y = devices(ui, p, left, right, y);
        let y = section_gap(ui, &cx, left, right, y, false);
        jam_out(ui, p, left, right, y)
    };

    // Everything above was painted in place; this claims its height, and
    // the next frame learns how tall the content is. The frame around it
    // adds the padding on both sides.
    let height = y - origin.y;
    ui.ctx()
        .data_mut(|data| data.insert_temp(height_id(key), height));
    ui.allocate_rect(
        Rect::from_min_max(origin, egui::pos2(right, y)),
        Sense::hover(),
    );
}

/// The id the content height is remembered under. Each tab keeps its own, so
/// switching between two tabs of different heights never shows a wrong size.
fn height_id(tab: Option<DevicesTab>) -> Id {
    let id = Id::unique("devices-popover-height");
    match tab {
        Some(DevicesTab::Devices) => id.with("devices"),
        Some(DevicesTab::Listen) => id.with("listen"),
        None => id,
    }
}

/// A row of the popover, as wide as its content.
fn row_at(left: f32, full: f32, y: f32, height: f32) -> Rect {
    Rect::from_min_size(egui::pos2(left, y), egui::vec2(full, height))
}

/// The hairline between two sections. The first section needs none.
fn section_gap(ui: &Ui, cx: &Cx, left: f32, right: f32, y: f32, first: bool) -> f32 {
    if first {
        return y;
    }
    let y = y + 8.0;
    widgets::divider(ui, cx, egui::Rangef::new(left, right), y);
    y + 12.0
}

/// This computer's outputs. The check marks the one in use and a pin the
/// ones the user pinned.
fn outputs(ui: &mut Ui, p: &mut Pass, left: f32, right: f32, mut y: f32) -> f32 {
    let cx = p.cx;
    let pal = cx.palette;
    let full = right - left;
    heading(ui, &cx, left, right, y, "THIS PC", None);
    y += 22.0;
    let devices = &p.model.devices;
    if devices.outputs_known {
        for output in &devices.outputs {
            let active = devices.active_output.as_deref() == Some(output.id.as_str());
            if output_row(
                ui,
                &cx,
                row_at(left, full, y, size::OUTPUT_ROW),
                output,
                active,
            ) {
                p.actions.push(Action::SelectOutput(output.id.clone()));
            }
            y += size::OUTPUT_ROW;
        }
    } else {
        text::line_in(
            ui,
            Role::Body,
            "Looking for audio outputs...",
            pal.dim,
            row_at(left, full, y, size::OUTPUT_ROW),
        );
        y += size::OUTPUT_ROW;
    }
    y
}

/// The user's other devices. Whichever has the speaker role plays; a click
/// on any other row asks for the sound to move there.
fn devices(ui: &mut Ui, p: &mut Pass, left: f32, right: f32, mut y: f32) -> f32 {
    let cx = p.cx;
    let pal = cx.palette;
    let full = right - left;
    let list = &p.model.devices.connect;
    let elsewhere = list.iter().any(|device| device.role == DeviceRole::Speaker);
    let playing = if elsewhere {
        "Playing on another device"
    } else {
        "Playing on this PC"
    };
    heading(ui, &cx, left, right, y, "YOUR DEVICES", Some(playing));
    y += 22.0;
    if elsewhere {
        let rect = row_at(left, full, y, size::DEVICE_ROW);
        if device_row(ui, &cx, rect, "this-pc", "This PC", DeviceKind::Pc, false) {
            p.actions
                .push(Action::Session(SessionCommand::PlayHere("this-pc".into())));
        }
        y += size::DEVICE_ROW;
    }
    for device in list {
        let here = device.role == DeviceRole::Speaker;
        let rect = row_at(left, full, y, size::DEVICE_ROW);
        if device_row(ui, &cx, rect, &device.id, &device.name, device.kind, here) {
            p.actions
                .push(Action::Session(SessionCommand::PlayHere(device.id.clone())));
        }
        y += size::DEVICE_ROW;
    }
    if list.is_empty() && !elsewhere {
        text::line_in(
            ui,
            Role::Small,
            "Pair a phone or a watch in Settings.",
            pal.faint,
            row_at(left, full, y, 28.0),
        );
        y += 28.0;
    }
    y
}

fn jam_card(ui: &mut Ui, p: &mut Pass, left: f32, right: f32, y: f32, available: f32) -> f32 {
    match p.model.devices.jam.status {
        JamStatus::In => jam_in(ui, p, left, right, y, available),
        JamStatus::Joining => jam_joining(ui, p, left, right, y),
        JamStatus::Out => jam_out(ui, p, left, right, y),
    }
}

/// No room: name yourself, host, or join with a code.
fn jam_out(ui: &mut Ui, p: &mut Pass, left: f32, right: f32, mut y: f32) -> f32 {
    let cx = p.cx;
    let pal = cx.palette;
    let full = right - left;
    let jam = &p.model.devices.jam;

    heading(ui, &cx, left, right, y, "LISTEN TOGETHER", None);
    y += 22.0;

    let name = row_at(left, full, y, size::FIELD_H);
    if let Some(name) = field(
        ui,
        &cx,
        name,
        "jam-name",
        Some(Icon::UserRound),
        &jam.your_name,
        "Your name",
    ) {
        p.actions
            .push(Action::Session(SessionCommand::SetName(name)));
    }
    y += size::FIELD_H + 10.0;

    let host_row = row_at(left, full, y, 36.0);
    let start_w = widgets::pill_width(ui, "Start", false);
    let start = Rect::from_min_size(
        egui::pos2(right - start_w, y + 3.0),
        egui::vec2(start_w, 30.0),
    );
    let host = icon_row(ui, &cx, host_row, "host", Icon::RadioTower, "Host a jam")
        || widgets::pill_at(
            ui,
            &cx,
            start,
            "start",
            "Start",
            None,
            widgets::Fill::Primary,
        )
        .clicked();
    if host {
        p.actions.push(Action::Session(SessionCommand::Host));
    }
    y += 38.0;

    text::line_in(
        ui,
        Role::Small,
        "or join with a code",
        pal.faint,
        row_at(left + 36.0, full - 36.0, y, 20.0),
    );
    y += 26.0;

    let join_w = widgets::pill_width(ui, "Join", false);
    let code = row_at(left, full - join_w - 8.0, y, size::FIELD_H);
    let join = Rect::from_min_size(
        egui::pos2(right - join_w, y),
        egui::vec2(join_w, size::FIELD_H),
    );
    if let Some(code) = field(
        ui,
        &cx,
        code,
        "jam-code",
        Some(Icon::QrCode),
        &jam.join_code,
        "Code",
    ) {
        p.actions
            .push(Action::Session(SessionCommand::SetJoinCode(code)));
    }
    if widgets::pill_at(ui, &cx, join, "join", "Join", None, widgets::Fill::Glass).clicked() {
        p.actions
            .push(Action::Session(SessionCommand::Join(jam.join_code.clone())));
    }
    y + size::FIELD_H
}

fn jam_joining(ui: &mut Ui, p: &mut Pass, left: f32, right: f32, y: f32) -> f32 {
    let cx = p.cx;
    let pal = cx.palette;
    let full = right - left;
    heading(ui, &cx, left, right, y, "LISTEN TOGETHER", None);
    let rect = row_at(left + 36.0, full - 36.0, y + 22.0, size::OUTPUT_ROW);
    icons::paint_at(
        ui,
        Rect::from_center_size(
            egui::pos2(left + 18.0, rect.center().y),
            egui::vec2(18.0, 18.0),
        ),
        Icon::LoaderCircle,
        16.0,
        pal.dim,
    );
    text::line_in(ui, Role::Body, "Joining...", pal.dim, rect);
    y + 22.0 + size::OUTPUT_ROW
}

/// In a room: the QR to join by, the mode, who is in it, what guests may do,
/// and the way out. `height` is what the popover has to offer, which decides
/// how large the QR can be.
fn jam_in(ui: &mut Ui, p: &mut Pass, left: f32, right: f32, mut y: f32, height: f32) -> f32 {
    let cx = p.cx;
    let pal = cx.palette;
    let full = right - left;
    let Some(room) = p.model.devices.jam.room.as_ref() else {
        return y;
    };
    let count = room.members.len();
    let members = if count == 1 {
        "1 member".to_owned()
    } else {
        format!("{count} members")
    };
    heading(ui, &cx, left, right, y, "LISTEN TOGETHER", Some(&members));
    y += 22.0;

    // The code as a QR, as wide as the popover when the window has the
    // height for it and for everything under it, and smaller otherwise. A
    // click shows it full size.
    let around = LISTEN_AROUND - if room.is_host { 0.0 } else { TOGGLES_H };
    let side = full.min((height - around).max(120.0));
    // The tile is as wide as the popover; the code in it is a square.
    let qr = row_at(left, full, y, side);
    let code = Rect::from_center_size(qr.center(), egui::vec2(side, side));
    ui.painter().rect_filled(qr, 14, Color32::WHITE);
    qr_code(ui, code, &room.invite_url);
    let hit = ui
        .interact(qr, ui.scope_id().with("qr"), Sense::click())
        .accessible_name("Show the QR code full size")
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if hit.clicked() {
        p.actions.push(Action::ShowJamQr);
    }
    y += side + 10.0;

    // The code in plain text, and a way to share it.
    let copy_w = widgets::pill_width(ui, "Copy link", true);
    text::line_in(
        ui,
        Role::Code,
        &room.code,
        pal.text,
        row_at(left + 4.0, full - copy_w - 12.0, y, 30.0),
    );
    let copy = Rect::from_min_size(egui::pos2(right - copy_w, y), egui::vec2(copy_w, 30.0));
    if widgets::pill_at(
        ui,
        &cx,
        copy,
        "copy",
        "Copy link",
        Some(Icon::Copy),
        widgets::Fill::Glass,
    )
    .clicked()
    {
        p.actions.push(Action::CopyText(room.invite_url.clone()));
    }
    y += 30.0 + 8.0;

    // Party or online: one switch whose name changes. Only the host decides.
    let party = room.mode == JamMode::Party;
    let switch = Rect::from_min_size(
        egui::pos2(left, y),
        egui::vec2(widgets::switch_width(ui, "Party mode", "Online mode"), 30.0),
    );
    if let Some(online) = widgets::mode_switch(
        ui,
        &cx,
        switch,
        "mode",
        ("Party mode", "Online mode"),
        !party,
        room.is_host,
    ) {
        let mode = if online {
            JamMode::Online
        } else {
            JamMode::Party
        };
        p.actions
            .push(Action::Session(SessionCommand::SetMode(mode)));
    }
    y += 30.0 + 6.0;
    let caption = if party {
        "One device plays. Everyone controls it."
    } else {
        "Everyone listens on their own device."
    };
    text::line_in(
        ui,
        Role::Small,
        caption,
        pal.faint,
        row_at(left + 4.0, full - 8.0, y, 18.0),
    );
    y += 18.0 + 8.0;

    // Who is in, as chips that wrap.
    let top = y;
    let bottom = ui
        .scope_builder(
            UiBuilder::new()
                .id_salt("members")
                .max_rect(row_at(left, full, top, 30.0))
                .layout(egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true)),
            |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                for member in &room.members {
                    ui.push_id(&member.id, |ui| {
                        let name_w = text::width(ui, Role::Small, &member.name).min(96.0);
                        let side = 34.0 + name_w + if member.is_host { 18.0 } else { 0.0 };
                        let (chip, _) =
                            ui.allocate_exact_size(egui::vec2(side, 30.0), Sense::hover());
                        let texture = member
                            .avatar
                            .as_deref()
                            .and_then(|url| p.art.placeholder(&p.ctx, url));
                        widgets::avatar(
                            ui,
                            &cx,
                            Rect::from_center_size(
                                egui::pos2(chip.left() + 15.0, chip.center().y),
                                egui::vec2(24.0, 24.0),
                            ),
                            texture,
                        );
                        let shown = text::line_in(
                            ui,
                            Role::Small,
                            &member.name,
                            if member.is_you { cx.lift() } else { pal.text },
                            Rect::from_min_size(
                                egui::pos2(chip.left() + 32.0, chip.top()),
                                egui::vec2(name_w, 30.0),
                            ),
                        );
                        if member.is_host {
                            icons::paint_at(
                                ui,
                                Rect::from_center_size(
                                    egui::pos2(shown.right() + 10.0, chip.center().y),
                                    egui::vec2(16.0, 16.0),
                                ),
                                Icon::Crown,
                                14.0,
                                cx.lift(),
                            );
                        }
                    });
                }
                ui.cursor().bottom()
            },
        )
        .inner;
    y = bottom.max(top) + 8.0;

    // What guests may do; the host's call.
    if room.is_host {
        let permissions = room.permissions.clone();
        for (index, (label, on)) in [
            ("Guests can add songs", permissions.add_songs),
            ("Guests can control playback", permissions.control_playback),
        ]
        .into_iter()
        .enumerate()
        {
            let rect = row_at(left, full, y, TOGGLE_ROW);
            if let Some(on) = toggle_row(ui, &cx, rect, index, label, on) {
                let mut next = permissions.clone();
                if index == 0 {
                    next.add_songs = on;
                } else {
                    next.control_playback = on;
                }
                p.actions
                    .push(Action::Session(SessionCommand::SetPermissions(next)));
            }
            y += TOGGLE_ROW;
        }
    }

    // The way out: a rounded rectangle that fits its label.
    y += 8.0;
    let label = if room.is_host { "End jam" } else { "Leave jam" };
    let text_w = text::width(ui, Role::Button, label);
    let leave = Rect::from_min_size(
        egui::pos2(right - text_w - 36.0, y),
        egui::vec2(text_w + 36.0, 34.0),
    );
    let response = ui
        .interact(leave, ui.scope_id().with("leave"), Sense::click())
        .accessible_name(label);
    let alpha = if response.is_pointer_button_down_on() {
        PRESSED
    } else if response.hovered() {
        BUTTON_HOVER
    } else {
        INPUT
    };
    ui.painter().rect_filled(leave, 10, pal.glass(alpha));
    text::line_centred(
        ui,
        Role::Button,
        label,
        if room.is_host { pal.danger } else { pal.text },
        leave.center(),
        text_w,
    );
    if response.clicked() {
        p.actions.push(Action::Session(SessionCommand::Leave));
    }
    y + 34.0
}

/// A section label, with an optional status flush right.
fn heading(ui: &Ui, cx: &Cx, left: f32, right: f32, y: f32, label: &str, status: Option<&str>) {
    let pal = cx.palette;
    text::line_in(
        ui,
        Role::Eyebrow,
        label,
        pal.faint,
        row_at(left, right - left, y, 20.0),
    );
    if let Some(status) = status {
        let width = text::width(ui, Role::Small, status).min((right - left) * 0.55);
        text::line_in(
            ui,
            Role::Small,
            status,
            pal.dim,
            Rect::from_min_size(egui::pos2(right - width, y), egui::vec2(width + 1.0, 20.0)),
        );
    }
}

/// One audio output. A check marks the one in use and a pin the ones the user
/// pinned. Returns true when the row was clicked.
fn output_row(ui: &mut Ui, cx: &Cx, rect: Rect, output: &OutputDevice, active: bool) -> bool {
    let pal = cx.palette;
    let response = ui
        .interact(rect, ui.scope_id().with(&output.id), Sense::click())
        .accessible_name(output.name.as_str());
    let hover = widgets::hover(ui, cx, &response);
    if hover > 0.001 {
        ui.painter()
            .rect_filled(rect, rect.height() / 2.0, pal.glass(HOVER * hover));
    }
    let mid = rect.center().y;
    if active {
        icons::paint_at(
            ui,
            Rect::from_center_size(egui::pos2(rect.left() + 18.0, mid), egui::vec2(18.0, 18.0)),
            Icon::Check,
            16.0,
            cx.lift(),
        );
    }
    let pin_w = if output.pinned { 30.0 } else { 0.0 };
    text::line_in(
        ui,
        Role::Body,
        &output.name,
        if active { pal.text } else { pal.dim },
        Rect::from_min_size(
            egui::pos2(rect.left() + 36.0, rect.top()),
            egui::vec2(rect.width() - 44.0 - pin_w, rect.height()),
        ),
    );
    if output.pinned {
        icons::paint_at(
            ui,
            Rect::from_center_size(egui::pos2(rect.right() - 15.0, mid), egui::vec2(16.0, 16.0)),
            Icon::Pin,
            14.0,
            pal.faint,
        );
    }
    response.clicked()
}

/// One of the user's devices: its name over "Playing here" or "Remote". Both
/// lines are centred on the row, inside its highlight. Returns true when a
/// row that is not playing was clicked.
fn device_row(
    ui: &mut Ui,
    cx: &Cx,
    rect: Rect,
    id: &str,
    name: &str,
    kind: DeviceKind,
    here: bool,
) -> bool {
    let pal = cx.palette;
    let response = ui
        .interact(rect, ui.scope_id().with(id), Sense::click())
        .accessible_name(name);
    let hover = widgets::hover(ui, cx, &response);
    if hover > 0.001 {
        ui.painter()
            .rect_filled(rect, rect.height() / 2.0, pal.glass(HOVER * hover));
    }
    let mid = rect.center().y;
    let badge = Rect::from_center_size(egui::pos2(rect.left() + 20.0, mid), egui::vec2(32.0, 32.0));
    ui.painter().rect_filled(badge, 10, pal.glass(INPUT));
    let icon = match kind {
        DeviceKind::Pc => Icon::Monitor,
        DeviceKind::Phone => Icon::Smartphone,
        DeviceKind::Watch => Icon::Watch,
        DeviceKind::Speaker => Icon::Speaker,
    };
    icons::paint_at(
        ui,
        badge,
        icon,
        17.0,
        if here { cx.lift() } else { pal.text },
    );

    // Two lines, centred on the row as one block with a hairline between
    // them, so neither touches the highlight's edge.
    let text_x = badge.right() + 10.0;
    let text_w = (rect.right() - 12.0 - text_x).max(20.0);
    let title_h = text::line_height(ui, Role::Title);
    let small_h = text::line_height(ui, Role::Small);
    const GAP: f32 = 1.0;
    text::line_centred_on(
        ui,
        Role::Title,
        name,
        pal.text,
        egui::pos2(text_x, mid - GAP / 2.0 - title_h / 2.0),
        text_w,
    );
    text::line_centred_on(
        ui,
        Role::Small,
        if here { "Playing here" } else { "Remote" },
        if here { cx.lift() } else { pal.dim },
        egui::pos2(text_x, mid + GAP / 2.0 + small_h / 2.0),
        text_w,
    );
    !here && response.clicked()
}

/// A row with one glyph and one label. Returns true when clicked.
fn icon_row(ui: &mut Ui, cx: &Cx, rect: Rect, salt: &'static str, icon: Icon, label: &str) -> bool {
    let pal = cx.palette;
    let response = ui
        .interact(rect, ui.scope_id().with(salt), Sense::click())
        .accessible_name(label);
    let hover = widgets::hover(ui, cx, &response);
    if hover > 0.001 {
        ui.painter()
            .rect_filled(rect, rect.height() / 2.0, pal.glass(HOVER * hover));
    }
    icons::paint_at(
        ui,
        Rect::from_center_size(
            egui::pos2(rect.left() + 18.0, rect.center().y),
            egui::vec2(18.0, 18.0),
        ),
        icon,
        16.0,
        mix(pal.dim, pal.text, hover),
    );
    text::line_in(
        ui,
        Role::Body,
        label,
        mix(pal.dim, pal.text, hover),
        Rect::from_min_size(
            egui::pos2(rect.left() + 36.0, rect.top()),
            egui::vec2(rect.width() - 48.0, rect.height()),
        ),
    );
    response.clicked()
}

/// A one-line text box. Returns the new text when it was edited.
fn field(
    ui: &mut Ui,
    cx: &Cx,
    rect: Rect,
    salt: &'static str,
    icon: Option<Icon>,
    value: &str,
    hint: &'static str,
) -> Option<String> {
    let pal = cx.palette;
    ui.painter().rect_filled(rect, 10, pal.glass(INPUT));
    let icon_w = if icon.is_some() { 34.0 } else { 0.0 };
    if let Some(icon) = icon {
        icons::paint_at(
            ui,
            Rect::from_min_size(
                egui::pos2(rect.left() + 13.0, rect.center().y - 8.5),
                egui::vec2(17.0, 17.0),
            ),
            icon,
            17.0,
            pal.faint,
        );
    }
    let mut draft = value.to_owned();
    let mut edited = None;
    ui.scope_builder(
        UiBuilder::new()
            .id_salt(salt)
            .max_rect(Rect::from_min_size(
                egui::pos2(rect.left() + 12.0 + icon_w, rect.top()),
                egui::vec2(rect.width() - 24.0 - icon_w, rect.height()),
            ))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            let response = ui
                .add(
                    egui::TextEdit::singleline(&mut draft)
                        .desired_width(f32::INFINITY)
                        .frame(egui::Frame::NONE)
                        .font(Role::Body.font())
                        .hint_text(hint),
                )
                // The box is known by its hint, as it is for someone
                // looking at it.
                .accessible_name(hint);
            if response.changed() {
                edited = Some(draft.clone());
            }
        },
    );
    edited
}

/// A label with an on/off switch on the right. Returns the new state when the
/// switch was flipped.
fn toggle_row(
    ui: &mut Ui,
    cx: &Cx,
    rect: Rect,
    index: usize,
    label: &str,
    on: bool,
) -> Option<bool> {
    let pal = cx.palette;
    text::line_in(
        ui,
        Role::Body,
        label,
        pal.dim,
        Rect::from_min_size(
            rect.min,
            egui::vec2(rect.width() - size::TOGGLE_W - 12.0, rect.height()),
        ),
    );
    let response = ui
        .push_id(index, |ui| {
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(rect)
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
                |ui| widgets::toggle(ui, cx, on),
            )
            .inner
        })
        .inner
        .accessible_name(label);
    response.changed().then_some(!on)
}

/// A QR code and the text it was built from. Building a code is too much
/// work to repeat every frame, so it stays in egui's memory until the text
/// changes.
struct KeptCode {
    text: String,
    code: Option<Arc<fast_qr::QRCode>>,
}

fn kept_code(ctx: &egui::Context, text: &str) -> Option<Arc<fast_qr::QRCode>> {
    let id = Id::unique("jam-qr-code");
    let kept = ctx
        .data(|data| data.get_temp::<Arc<KeptCode>>(id))
        .filter(|kept| kept.text == text)
        .unwrap_or_else(|| {
            Arc::new(KeptCode {
                text: text.to_owned(),
                // Medium error correction: a phone reads it more surely when
                // the code is small on the screen or seen at an angle.
                code: fast_qr::QRBuilder::new(text.as_bytes())
                    .ecl(fast_qr::ECL::M)
                    .build()
                    .ok()
                    .map(Arc::new),
            })
        });
    let code = kept.code.clone();
    ctx.data_mut(|data| data.insert_temp(id, kept));
    code
}

/// Draws `text` as a QR code that fills `tile`. The tile must be light, and
/// it holds the four modules of quiet zone the code needs on every side.
fn qr_code(ui: &Ui, tile: Rect, text: &str) {
    let Some(code) = kept_code(ui.ctx(), text) else {
        return;
    };
    let n = code.size;
    let unit = tile.width() / (n + 8) as f32;
    let origin = tile.min + egui::vec2(4.0 * unit, 4.0 * unit);
    // One rectangle per run of dark modules in a row.
    for (row, modules) in code.data[..n * n].chunks_exact(n).enumerate() {
        let mut col = 0;
        while col < n {
            if !modules[col].value() {
                col += 1;
                continue;
            }
            let start = col;
            while col < n && modules[col].value() {
                col += 1;
            }
            let top = origin.y + row as f32 * unit;
            ui.painter().rect_filled(
                Rect::from_min_max(
                    egui::pos2(origin.x + start as f32 * unit, top),
                    // A hair over the edge, so no seam shows between rows.
                    egui::pos2(origin.x + col as f32 * unit + 0.3, top + unit + 0.3),
                ),
                0.0,
                Color32::BLACK,
            );
        }
    }
}
