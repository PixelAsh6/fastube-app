//! Empty eframe app: the idle RAM/CPU floor for the toolkit itself.
//! `--spin` keeps repainting at `--fps` so the pure framework cost per frame
//! (context pass + tessellation of nothing + render + present) can be measured.

use std::time::Duration;

use eframe::egui;

struct Empty {
    spin: bool,
    fps: f32,
}

impl eframe::App for Empty {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if self.spin {
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64(1.0 / self.fps as f64));
        }
    }
}

fn main() -> Result<(), eframe::Error> {
    let mut spin = false;
    let mut fps = 144.0;
    let mut vsync = true;
    let mut it = std::env::args().skip(1);
    while let Some(k) = it.next() {
        match k.as_str() {
            "--spin" => spin = true,
            "--fps" => fps = it.next().and_then(|v| v.parse().ok()).unwrap_or(144.0),
            "--novsync" => vsync = false,
            _ => {}
        }
    }
    eframe::run_native(
        "floor",
        eframe::NativeOptions {
            renderer: eframe::Renderer::Glow,
            glow_options: egui_glow::GlowConfiguration {
                vsync,
                ..Default::default()
            },
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([1600.0, 900.0])
                .with_title("FasTUBE floor"),
            ..Default::default()
        },
        Box::new(|_cc| Ok(Box::new(Empty { spin, fps }))),
    )
}
