//! App settings: persisted as JSON in %APPDATA%\fastube\settings.json.
//! Platform-neutral shape so the Kotlin app can mirror it.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// What quality downloads save. AacPremium only produces 256 kbps files on
/// Premium accounts; on free accounts the API silently serves 128 kbps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DownloadFormat {
    /// itag 140, ~128 kbps AAC in m4a. Works on every account.
    #[default]
    Aac128,
    /// itag 141/333, 256 kbps AAC in m4a (Premium tier).
    AacPremium,
    /// itag 251, ~128 kbps Opus in webm. Smallest files.
    Opus,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    Dark,
    Light,
    #[default]
    FollowSystem,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub language: String,
    pub theme: Theme,
    pub download_format: DownloadFormat,
    /// Empty = the default Music\FasTUBE folder, resolved by the caller.
    pub download_dir: Option<String>,
    /// Crossfade length in seconds, 0 disables. Engine clamps to [0, 12].
    pub crossfade_seconds: u32,
    /// LUFS normalization toward -14.
    pub normalize: bool,
    /// Last playback volume, 0.0-1.0, restored on launch.
    pub volume: f32,
    /// When the queue runs dry, fetch a YouTube radio to keep playing.
    /// Off = playback stops after the last queued track.
    pub radio_autoplay: bool,
    /// Keep the player bar visible while nothing plays. Off = the bar only
    /// appears once a song starts.
    pub show_idle_player_bar: bool,
    /// Remembered expanded sidebar width; None = the 210 default.
    pub sidebar_width: Option<f32>,
    /// Remembered queue panel width; None = the 300 default.
    pub queue_width: Option<f32>,
    /// Accent tint override (hex like "#9a52ff"); None = brand purple when
    /// idle, art-sampled color while playing.
    pub accent_tint: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: "en".to_string(),
            theme: Theme::FollowSystem,
            download_format: DownloadFormat::Aac128,
            download_dir: None,
            crossfade_seconds: 4,
            normalize: true,
            volume: 0.62,
            radio_autoplay: true,
            show_idle_player_bar: false,
            sidebar_width: None,
            queue_width: None,
            accent_tint: None,
        }
    }
}

impl Settings {
    /// Load from `path`; a missing or unparsable file falls back to defaults.
    pub fn load(path: &Path) -> Self {
        std::fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let bytes = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(path, bytes)
    }

    /// The download folder: the setting when present, else the default
    /// `Music\FasTUBE` under the user profile.
    pub fn download_folder(&self) -> PathBuf {
        if let Some(dir) = &self.download_dir {
            return PathBuf::from(dir);
        }
        let music = std::env::var("USERPROFILE")
            .map(|home| PathBuf::from(home).join("Music"))
            .unwrap_or_else(|_| PathBuf::from("."));
        music.join("FasTUBE")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_sensible() {
        let s = Settings::default();
        assert_eq!(s.download_format, DownloadFormat::Aac128);
        assert_eq!(s.crossfade_seconds, 4);
        assert!(s.normalize);
        assert!(s.download_dir.is_none());
    }

    #[test]
    fn roundtrips_through_json() {
        let s = Settings {
            download_format: DownloadFormat::AacPremium,
            theme: Theme::Dark,
            download_dir: Some("D:/music".into()),
            crossfade_seconds: 0,
            normalize: false,
            volume: 0.5,
            ..Default::default()
        };
        let json = serde_json::to_string(&s).unwrap();
        let back: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(s, back);
    }

    #[test]
    fn load_missing_file_gives_defaults() {
        let s = Settings::load(Path::new("Z:/definitely/missing/settings.json"));
        assert_eq!(s, Settings::default());
    }

    #[test]
    fn save_and_load_roundtrip() {
        let dir = std::env::temp_dir().join(format!("fastube-core-test-{}", std::process::id()));
        let path = dir.join("settings.json");
        let s = Settings {
            download_format: DownloadFormat::Opus,
            ..Default::default()
        };
        s.save(&path).unwrap();
        let back = Settings::load(&path);
        assert_eq!(back.download_format, DownloadFormat::Opus);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn download_folder_defaults_under_music() {
        let s = Settings::default();
        let folder = s.download_folder();
        assert!(folder.ends_with("FasTUBE"));
    }
}
