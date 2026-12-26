//! The design lab: the real UI drawn from the sample model, with switches
//! for theme, window size and panel state.
//!
//! Run it with `cargo run -p fastube-ui --example design_lab`.

use eframe::egui;
use fastube_core::action::{Action, SessionCommand};
use fastube_core::model::{JamStatus, Model, UiTheme, sample_model};
use fastube_ui::lab;
use fastube_ui::pages;
use fastube_ui::shell::{Panel, Shell};
use fastube_ui::theme;

const SIZES: [(&str, f32, f32); 4] = [
    ("760 x 480", 760.0, 480.0),
    ("1000 x 640", 1000.0, 640.0),
    ("1280 x 800", 1280.0, 800.0),
    ("1920 x 1080", 1920.0, 1080.0),
];

struct LabApp {
    shell: Shell,
    model: Model,
    /// Theme currently handed to egui, so it is only switched when it changes.
    shown_theme: Option<UiTheme>,
    /// The last few actions, shown in the controls window.
    last: Vec<String>,
    controls_open: bool,
}

impl LabApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::install(&cc.egui_ctx);
        Self {
            shell: Shell::new(),
            model: sample_model(),
            shown_theme: None,
            last: Vec::new(),
            controls_open: true,
        }
    }

    fn controls(&mut self, ctx: &egui::Context) {
        if !self.controls_open {
            return;
        }
        // Pinned above the player bar on the left, so it covers neither a page
        // heading nor the devices popover, which opens on the right. F1 hides
        // it for an unobstructed look.
        egui::Window::new("Design lab (F1 hides this)")
            .id(egui::Id::unique("design-lab"))
            .open(&mut self.controls_open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::LEFT_BOTTOM, egui::vec2(16.0, -102.0))
            .show(ctx, |ui| {
                ui.label(egui::RichText::new("Theme").strong());
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.model.prefs.theme, UiTheme::Dark, "Dark");
                    ui.selectable_value(&mut self.model.prefs.theme, UiTheme::Light, "Light");
                });
                ui.checkbox(&mut self.model.perf.reduce_motion, "Reduce motion");
                ui.checkbox(&mut self.model.prefs.sidebar_collapsed, "Collapse sidebar");

                let mut queue = self.shell.state.panel == Panel::Queue;
                let mut lyrics = self.shell.state.panel == Panel::Lyrics;
                let mut devices = self.shell.state.devices_open;
                ui.horizontal(|ui| {
                    ui.checkbox(&mut queue, "Queue panel");
                    ui.checkbox(&mut lyrics, "Lyrics panel");
                    ui.checkbox(&mut devices, "Devices popover");
                });
                self.shell.state.panel = match (queue, lyrics) {
                    (true, _) => Panel::Queue,
                    (_, true) => Panel::Lyrics,
                    _ => Panel::None,
                };
                self.shell.state.devices_open = devices;

                // Both looks of the listen-together card: no room, and a room.
                let started = self.model.devices.jam.status == JamStatus::In;
                let mut jam = started;
                ui.checkbox(&mut jam, "Jam started");
                if jam != started {
                    let command = if jam {
                        SessionCommand::Host
                    } else {
                        SessionCommand::Leave
                    };
                    lab::apply(
                        &mut self.model,
                        &mut self.shell.state,
                        &Action::Session(command),
                    );
                }

                ui.label(egui::RichText::new("Window").strong());
                ui.horizontal_wrapped(|ui| {
                    for (label, width, height) in SIZES {
                        if ui.small_button(label).clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                                width, height,
                            )));
                        }
                    }
                });
                ui.checkbox(&mut self.model.player.playing, "Playing");
                ui.checkbox(&mut self.model.prefs.show_idle_bar, "Keep bar when idle");

                if !self.last.is_empty() {
                    ui.separator();
                    ui.label(egui::RichText::new("Last actions").strong());
                    for line in &self.last {
                        ui.label(line);
                    }
                }
            });
    }
}

impl eframe::App for LabApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let theme = self.model.prefs.theme;
        if self.shown_theme != Some(theme) {
            ui.ctx().set_theme(match theme {
                UiTheme::Dark => egui::ThemePreference::Dark,
                UiTheme::Light => egui::ThemePreference::Light,
            });
            self.shown_theme = Some(theme);
        }

        if ui.ctx().input(|i| i.key_pressed(egui::Key::F1)) {
            self.controls_open = !self.controls_open;
        }

        let actions = self.shell.draw(ui, &self.model, &mut pages::current);
        if !actions.is_empty() {
            for action in &actions {
                lab::apply(&mut self.model, &mut self.shell.state, action);
                let text = format!("{action:?}");
                let text: String = text.chars().take(110).collect();
                self.last.push(text);
            }
            let extra = self.last.len().saturating_sub(4);
            self.last.drain(..extra);
        }
        self.controls(ui.ctx());
        if !self.controls_open {
            // Where the controls went.
            ui.painter().text(
                egui::pos2(ui.max_rect().left() + 16.0, ui.max_rect().bottom() - 102.0),
                egui::Align2::LEFT_BOTTOM,
                "F1: design lab controls",
                egui::FontId::new(13.0, egui::FontFamily::Proportional),
                ui.visuals().text_color(),
            );
        }
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1200.0, 780.0])
            .with_min_inner_size([760.0, 480.0])
            .with_title("FasTUBE design lab")
            .with_decorations(false),
        system_font_fallback: true,
        ..Default::default()
    };
    eframe::run_native(
        "FasTUBE design lab",
        options,
        Box::new(|cc| Ok(Box::new(LabApp::new(cc)))),
    )
}
