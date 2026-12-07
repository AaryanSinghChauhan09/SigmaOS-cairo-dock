//! Cairo-Dock configuration — dock state model.
//!
//! Cairo-Dock's persistent state is spread across `.cairodock` files and
//! per-applet launchers; this module models the user-facing dock
//! configuration as JSON:
//!
//! ```json
//! {
//!   "position": "bottom",
//!   "icon-size": 48,
//!   "autohide": true,
//!   "theme": "default",
//!   "launchers": ["firefox.desktop", "org.gnome.Terminal.desktop"],
//!   "show-dock": true
//! }
//! ```
//!
//! `launchers` entries are freedesktop desktop-file ids (resolved via the
//! applications dirs) or absolute paths/commands for non-desktop items.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Errors for dock config operations.
#[derive(Debug)]
pub enum DockError {
    Io(std::io::Error),
    Json(serde_json::Error),
    BadPosition(String),
}

impl std::fmt::Display for DockError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "i/o: {e}"),
            Self::Json(e) => write!(f, "json: {e}"),
            Self::BadPosition(p) => write!(f, "unknown position '{p}'"),
        }
    }
}

impl std::error::Error for DockError {}

impl From<std::io::Error> for DockError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<serde_json::Error> for DockError {
    fn from(e: serde_json::Error) -> Self {
        Self::Json(e)
    }
}

/// Dock edge position.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Position {
    Top,
    Bottom,
    Left,
    Right,
}

impl Position {
    /// Parse a position string.
    pub fn parse(s: &str) -> Result<Self, DockError> {
        match s.to_ascii_lowercase().as_str() {
            "top" => Ok(Self::Top),
            "bottom" => Ok(Self::Bottom),
            "left" => Ok(Self::Left),
            "right" => Ok(Self::Right),
            other => Err(DockError::BadPosition(other.to_string())),
        }
    }
}

impl std::fmt::Display for Position {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Top => "top",
            Self::Bottom => "bottom",
            Self::Left => "left",
            Self::Right => "right",
        })
    }
}

/// Cairo-Dock configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DockConfig {
    /// Dock edge.
    #[serde(default = "default_position", rename = "position")]
    pub position: Position,
    /// Icon size in pixels.
    #[serde(default = "default_icon_size", rename = "icon-size")]
    pub icon_size: u32,
    /// Auto-hide until mouse approaches.
    #[serde(default)]
    pub autohide: bool,
    /// Theme name (subdir of the cairo-dock themes dir).
    #[serde(default = "default_theme")]
    pub theme: String,
    /// Pinned launcher entries: desktop-file ids, absolute paths, or
    /// `exec:`-prefixed commands.
    #[serde(default)]
    pub launchers: Vec<String>,
    /// Whether the dock is visible at all.
    #[serde(default = "default_true", rename = "show-dock")]
    pub show_dock: bool,
    /// Magnification factor (1.0 = off).
    #[serde(default = "default_magnification", rename = "magnification")]
    pub magnification: f64,
    /// Arbitrary extra keys.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

fn default_position() -> Position {
    Position::Bottom
}
fn default_icon_size() -> u32 {
    48
}
fn default_theme() -> String {
    "default".into()
}
fn default_true() -> bool {
    true
}
fn default_magnification() -> f64 {
    1.0
}

impl Default for DockConfig {
    fn default() -> Self {
        Self {
            position: Position::Bottom,
            icon_size: 48,
            autohide: false,
            theme: "default".into(),
            launchers: Vec::new(),
            show_dock: true,
            magnification: 1.0,
            extra: serde_json::Map::new(),
        }
    }
}

impl DockConfig {
    /// Parse config JSON.
    pub fn parse(text: &str) -> Result<Self, DockError> {
        Ok(serde_json::from_str(text)?)
    }

    /// Load from file.
    pub fn load(path: &Path) -> Result<Self, DockError> {
        let text = std::fs::read_to_string(path)?;
        Self::parse(&text)
    }

    /// Serialize to pretty JSON.
    pub fn to_json(&self) -> Result<String, DockError> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    /// Pin a launcher (idempotent — no duplicates).
    pub fn pin(&mut self, launcher: &str) -> bool {
        if self.launchers.iter().any(|l| l == launcher) {
            return false;
        }
        self.launchers.push(launcher.to_string());
        true
    }

    /// Unpin a launcher.
    pub fn unpin(&mut self, launcher: &str) -> bool {
        let before = self.launchers.len();
        self.launchers.retain(|l| l != launcher);
        self.launchers.len() != before
    }

    /// Move a launcher to a new index.
    pub fn reorder(&mut self, from: usize, to: usize) -> bool {
        if from >= self.launchers.len() || to >= self.launchers.len() {
            return false;
        }
        let item = self.launchers.remove(from);
        self.launchers.insert(to, item);
        true
    }

    /// Resolve a launcher entry to a desktop file path, if it is a
    /// desktop id. Searches XDG applications dirs (user first).
    pub fn resolve_launcher(&self, entry: &str) -> Option<PathBuf> {
        if entry.ends_with(".desktop") || entry.contains('/') {
            // explicit path or id — check applications dirs
            let id = if entry.ends_with(".desktop") {
                entry.to_string()
            } else {
                format!("{entry}.desktop")
            };
            for dir in launcher_dirs() {
                let p = dir.join(&id);
                if p.exists() {
                    return Some(p);
                }
            }
            let direct = PathBuf::from(entry);
            return direct.exists().then_some(direct);
        }
        None
    }

    /// Default config path candidates.
    pub fn default_paths() -> Vec<PathBuf> {
        let mut v = Vec::new();
        if let Ok(x) = std::env::var("XDG_CONFIG_HOME") {
            v.push(PathBuf::from(x).join("cairo-dock/dock.json"));
        }
        if let Ok(h) = std::env::var("HOME") {
            v.push(PathBuf::from(h).join(".config/cairo-dock/dock.json"));
        }
        v.push(PathBuf::from("/etc/xdg/cairo-dock/dock.json"));
        v
    }
}

/// XDG applications dirs for launcher resolution.
pub fn launcher_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(x) = std::env::var("XDG_DATA_HOME") {
        dirs.push(PathBuf::from(x).join("applications"));
    } else if let Ok(h) = std::env::var("HOME") {
        dirs.push(PathBuf::from(h).join(".local/share/applications"));
    }
    let xdg =
        std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    for d in xdg.split(':') {
        if !d.trim().is_empty() {
            dirs.push(PathBuf::from(d.trim()).join("applications"));
        }
    }
    dirs
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
        "position": "left",
        "icon-size": 64,
        "autohide": true,
        "theme": "dark",
        "launchers": ["firefox.desktop", "org.gnome.Terminal.desktop"],
        "magnification": 1.5
    }"#;

    #[test]
    fn parses_dock_config() {
        let cfg = DockConfig::parse(SAMPLE).unwrap();
        assert_eq!(cfg.position, Position::Left);
        assert_eq!(cfg.icon_size, 64);
        assert!(cfg.autohide);
        assert_eq!(cfg.launchers.len(), 2);
        assert_eq!(cfg.magnification, 1.5);
    }

    #[test]
    fn pin_unpin_reorder() {
        let mut cfg = DockConfig::default();
        assert!(cfg.pin("a.desktop"));
        assert!(cfg.pin("b.desktop"));
        assert!(!cfg.pin("a.desktop")); // dup
        assert!(cfg.reorder(0, 1));
        assert_eq!(cfg.launchers, vec!["b.desktop", "a.desktop"]);
        assert!(cfg.unpin("a.desktop"));
        assert!(!cfg.unpin("a.desktop"));
    }

    #[test]
    fn roundtrip() {
        let cfg = DockConfig::parse(SAMPLE).unwrap();
        let cfg2 = DockConfig::parse(&cfg.to_json().unwrap()).unwrap();
        assert_eq!(cfg.position, cfg2.position);
        assert_eq!(cfg.launchers, cfg2.launchers);
    }

    #[test]
    fn defaults() {
        let cfg = DockConfig::default();
        assert_eq!(cfg.position, Position::Bottom);
        assert!(!cfg.autohide);
        assert!(cfg.show_dock);
    }
}
