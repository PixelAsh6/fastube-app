//! # fastube-ui
//!
//! Everything the Windows app draws, and nothing else. The UI renders from a
//! `fastube_core::model::Model`, keeps its own ephemeral state, and returns
//! `fastube_core::Action` values for the app to carry out. It never touches
//! the network, the audio engine or the file system.
//!
//! - [`theme`]: palette, type roles, sizes, and how they are installed into egui.
//! - [`icons`]: the Lucide icon font, one enum entry per icon the app uses.
//! - [`text`]: the only place text is laid out; records overflow for layout tests.
//! - [`motion`]: easing and animators that converge exactly.
//! - [`layout`]: grid and breakpoint rules shared by every screen.
//! - [`art`]: cover textures (size buckets, LRU budget), procedural covers, accent colour.
//! - [`widgets`]: buttons, pills, chips, cards, rows and the other building blocks.
//! - [`shell`]: the frame of the window: background, panels, right panel.
//! - [`chrome`]: the title row, the sidebar and the player bar.
//! - [`devices`]: the devices popover: outputs, Connect, listening together.
//! - [`pages`]: what goes in the content area.
//! - [`menus`]: the context menus of a song and of a card.
//! - [`dialogs`]: the add-to-playlist picker and confirmations.
//! - [`settings`]: the settings sheet and its panes.
//! - [`toasts`]: the one-line results above the player bar.
//! - [`fullscreen`]: the fullscreen view.
//! - [`lab`]: applies actions to the sample model, for the design lab and tests.

pub mod art;
pub mod chrome;
pub mod devices;
pub mod dialogs;
pub mod fullscreen;
pub mod icons;
pub mod lab;
pub mod layout;
pub mod menus;
pub mod motion;
pub mod pages;
pub mod settings;
pub mod shell;
pub mod text;
pub mod theme;
pub mod toasts;
pub mod widgets;
