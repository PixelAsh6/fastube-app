//! Pages. Each one draws into the content area, from the model, and keeps
//! its own scroll position.

use egui::Ui;

use crate::shell::{Geometry, Pass};

mod home;

pub use home::home;

/// Draws the page the navigation is on. A page that is not drawn yet falls
/// back to Home, so the lab always shows something.
pub fn current(ui: &mut Ui, p: &mut Pass, g: &Geometry) {
    home(ui, p, g)
}
