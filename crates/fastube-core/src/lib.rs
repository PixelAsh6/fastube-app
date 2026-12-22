//! # fastube-core
//!
//! Platform-neutral models shared by the Windows app and (as a logic spec)
//! the Kotlin app: settings shape and queue behaviour.

pub mod settings;

pub use settings::{DownloadFormat, Settings, Theme};
