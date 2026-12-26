//! # fastube-core
//!
//! Platform-neutral models shared by the Windows app and (as a logic spec)
//! the Kotlin app: settings shape, queue behaviour, the domain the UI draws
//! from and the actions it emits.

pub mod action;
pub mod domain;
pub mod model;
pub mod queue;
pub mod settings;

pub use action::{Action, Rating, SessionCommand, Setting, SettingsPane};
pub use model::Model;
pub use queue::{QueueModel, Repeat};
pub use settings::{DownloadFormat, Settings, Theme};
