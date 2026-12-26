//! Shared by the integration tests: the design lab inside a headless harness.
//!
//! The harness runs the real shell on the sample model, the way the design
//! lab does, so a test can settle a screen, look for text that does not fit,
//! click and type, and render a picture.

#![allow(dead_code)]

use std::path::PathBuf;

use egui::{UiBuilder, Vec2};
use egui_kittest::{Harness, SnapshotError, SnapshotOptions};
use fastube_core::action::Action;
use fastube_core::model::{Model, sample_model};
use fastube_ui::lab;
use fastube_ui::shell::{Geometry, Pass, Shell, UiState};
use fastube_ui::text;
use fastube_ui::theme;

/// Window sizes every screen is checked at, smallest first.
pub const SIZES: [(&str, Vec2); 4] = [
    ("760x480", Vec2::new(760.0, 480.0)),
    ("1000x640", Vec2::new(1000.0, 640.0)),
    ("1280x800", Vec2::new(1280.0, 800.0)),
    ("1920x1080", Vec2::new(1920.0, 1080.0)),
];

/// What fills the content area.
pub type Page = fn(&mut egui::Ui, &mut Pass<'_>, &Geometry);

/// Frames per second of virtual time the harness steps in.
const FPS: f32 = 60.0;

/// The design lab without its window: the shell, the model it draws from,
/// and what the last frame asked for.
pub struct Lab {
    pub shell: Shell,
    pub model: Model,
    pub actions: Vec<Action>,
    page: Page,
}

impl Lab {
    /// A lab on the sample model, with its popover closed and no panel.
    pub fn new() -> Self {
        Self::with(sample_model(), UiState::default())
    }

    pub fn with(model: Model, state: UiState) -> Self {
        let mut shell = Shell::new();
        shell.state = state;
        Self {
            shell,
            model,
            actions: Vec::new(),
            page: fastube_ui::pages::home,
        }
    }

    /// Shows another page in the content area.
    pub fn on_page(mut self, page: Page) -> Self {
        self.page = page;
        self
    }

    pub fn state(&self) -> &UiState {
        &self.shell.state
    }
}

impl Default for Lab {
    fn default() -> Self {
        Self::new()
    }
}

fn frame(ui: &mut egui::Ui, lab: &mut Lab) {
    // The harness pads its Ui with a margin; the app fills its window from
    // corner to corner, so the shell draws into a child that does.
    let screen = ui.ctx().input(|i| i.viewport_rect());
    let mut window = ui.new_child(UiBuilder::new().id_salt("app").max_rect(screen));
    let page = lab.page;
    let actions = lab
        .shell
        .draw(&mut window, &lab.model, &mut |ui, pass, geometry| {
            page(ui, pass, geometry);
        });
    window.advance_cursor_after_rect(screen);
    // The lab's stand-in for the app carries each action out at once.
    for action in &actions {
        lab::apply(&mut lab.model, &mut lab.shell.state, action);
    }
    lab.actions = actions;
}

/// Where the rendered pictures and their baselines live. `design/` is kept
/// out of the repository, so the baselines are this machine's own.
fn picture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../design/snapshots")
        .canonicalize()
        .unwrap_or_else(|_| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../design/snapshots")
        })
}

/// Builds the harness around `lab`, dark theme, 1200 x 780 unless said else.
pub fn harness(size: Vec2, lab: Lab) -> Harness<'static, Lab> {
    Harness::builder()
        .with_size(size)
        .with_step_dt(1.0 / FPS)
        .with_max_steps(600)
        .with_render_cursor(false)
        .with_options(SnapshotOptions::default().output_path(picture_dir()))
        .with_context_setup(|ctx| {
            theme::install(ctx);
            ctx.set_theme(egui::ThemePreference::Dark);
        })
        .build_ui_state(frame, lab)
}

/// Runs the lab for `secs` of virtual time, so every animation has ended.
pub fn settle(harness: &mut Harness<'_, Lab>, secs: f32) {
    harness.run_steps((secs * FPS).ceil() as usize);
}

/// Draws one more frame under the probe and fails if a text was cut off or
/// drawn over another. With `FASTUBE_PROBE_REPORT` set the problems are
/// only printed, to see what a screen is doing wrong.
pub fn expect_clean(harness: &mut Harness<'_, Lab>, name: &str) {
    text::probe_begin();
    harness.step();
    let report = text::probe_end();
    for cut in &report.cut {
        eprintln!(
            "{name}: cut {} at ({:.1}, {:.1}) {:.1} x {:.1}, clip ({:.1}, {:.1}) {:.1} x {:.1}",
            cut.what,
            cut.rect.left(),
            cut.rect.top(),
            cut.rect.width(),
            cut.rect.height(),
            cut.clip.left(),
            cut.clip.top(),
            cut.clip.width(),
            cut.clip.height(),
        );
    }
    for over in &report.overlapped {
        eprintln!(
            "{name}: {} at ({:.1}, {:.1}) over {} at ({:.1}, {:.1})",
            over.first.0,
            over.first.1.left(),
            over.first.1.top(),
            over.second.0,
            over.second.1.left(),
            over.second.1.top(),
        );
    }
    if std::env::var_os("FASTUBE_PROBE_REPORT").is_some() {
        return;
    }
    assert!(
        report.cut.is_empty(),
        "{name}: {} texts are cut off",
        report.cut.len()
    );
    assert!(
        report.overlapped.is_empty(),
        "{name}: {} pairs of text are drawn over each other",
        report.overlapped.len()
    );
}

/// Renders the screen and compares it with its baseline picture. Skipped
/// where no baseline can exist: in CI, which has neither the pictures nor a
/// GPU, and wherever `FASTUBE_NO_SNAPSHOTS` is set.
///
/// A screen without a baseline is only announced: its picture is written
/// next to where the baseline goes. Look at it, then accept it with
/// `UPDATE_SNAPSHOTS=true`. A changed picture fails the test and leaves
/// `.new.png` and `.diff.png` beside the baseline.
pub fn snapshot(harness: &mut Harness<'_, Lab>, name: &str) {
    if std::env::var_os("FASTUBE_NO_SNAPSHOTS").is_some() || std::env::var_os("CI").is_some() {
        return;
    }
    match harness.try_snapshot(name) {
        Ok(()) => {}
        Err(SnapshotError::OpenSnapshot { .. }) => eprintln!("no baseline yet for {name}"),
        Err(error) => panic!("snapshot {name}: {error}"),
    }
}
