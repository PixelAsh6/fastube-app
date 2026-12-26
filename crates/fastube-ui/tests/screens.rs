//! Every screen of the design lab, drawn headless: no text may leave its
//! place, and each screen has a picture that is compared with its baseline.

mod common;

use common::{Lab, SIZES, expect_clean, harness, settle, snapshot};
use egui_kittest::Harness;
use fastube_core::action::{Action, SessionCommand};
use fastube_core::model::{JamStatus, Model, sample_model};
use fastube_ui::lab;
use fastube_ui::shell::{DevicesTab, Panel, UiState};

const PANELS: [(Panel, &str); 3] = [
    (Panel::None, ""),
    (Panel::Queue, "-queue"),
    (Panel::Lyrics, "-lyrics"),
];

#[test]
fn home_fits_at_every_size_and_panel() {
    for (size, dims) in SIZES {
        for (panel, tag) in PANELS {
            let state = UiState {
                panel,
                ..UiState::default()
            };
            let mut screen = harness(dims, Lab::with(sample_model(), state));
            settle(&mut screen, 1.0);
            let name = format!("home-{size}{tag}");
            expect_clean(&mut screen, &name);
            snapshot(&mut screen, &name);
        }
    }
}

/// The popover with no room, hosting, as a guest, and while joining.
#[test]
fn devices_popover_fits_at_every_size_and_state() {
    for (size, dims) in SIZES {
        let mut out = sample_model();
        lab::apply(
            &mut out,
            &mut UiState::default(),
            &Action::Session(SessionCommand::Leave),
        );
        popover(
            dims,
            out,
            DevicesTab::Devices,
            &format!("devices-out-{size}"),
        );

        for tab in [DevicesTab::Devices, DevicesTab::Listen] {
            let tag = match tab {
                DevicesTab::Devices => "devices",
                DevicesTab::Listen => "listen",
            };
            popover(
                dims,
                sample_model(),
                tab,
                &format!("popover-host-{tag}-{size}"),
            );
        }

        let mut guest = sample_model();
        lab::apply(
            &mut guest,
            &mut UiState::default(),
            &Action::Session(SessionCommand::Join("AB12CD".into())),
        );
        popover(
            dims,
            guest,
            DevicesTab::Listen,
            &format!("popover-guest-{size}"),
        );

        let mut joining = sample_model();
        joining.devices.jam.status = JamStatus::Joining;
        joining.devices.jam.room = None;
        popover(
            dims,
            joining,
            DevicesTab::Listen,
            &format!("popover-joining-{size}"),
        );
    }
}

fn popover(dims: egui::Vec2, model: Model, tab: DevicesTab, name: &str) {
    let state = UiState {
        devices_open: true,
        devices_tab: tab,
        ..UiState::default()
    };
    let mut screen = harness(dims, Lab::with(model, state));
    settle(&mut screen, 1.0);
    expect_clean(&mut screen, name);
    snapshot(&mut screen, name);
}

/// The room's QR over the whole window, as a host sees it.
#[test]
fn jam_qr_fills_the_window() {
    for (size, dims) in SIZES {
        let state = UiState {
            devices_open: true,
            devices_tab: DevicesTab::Listen,
            jam_qr: true,
            ..UiState::default()
        };
        let mut screen: Harness<'_, Lab> = harness(dims, Lab::with(sample_model(), state));
        settle(&mut screen, 1.0);
        let name = format!("jam-qr-{size}");
        expect_clean(&mut screen, &name);
        snapshot(&mut screen, &name);
    }
}
