//! The context menus: the song menu (like and dislike, add to a playlist,
//! play next, add to the queue, start a radio, go to the album, go to the
//! artist, copy the link, download) and the card menu (play, shuffle play,
//! open, copy the link, download). A page asks for one by putting it into
//! `UiState.menu`.

use egui::Ui;

use crate::shell::{Geometry, Pass};

/// Draws the open context menu.
pub(crate) fn draw(_root: &mut Ui, _p: &mut Pass, _g: &Geometry) {}
