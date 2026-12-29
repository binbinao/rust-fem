//! GUI-local preference persistence.
//!
//! Preferences live in `~/Library/Application Support/rust-fem Pre-Post/preferences.json`.
//! `PreferencesStore` accepts an explicit path so tests can use a temporary directory.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::theme::ThemePreference;

pub const APP_SUPPORT_FOLDER: &str = "rust-fem Pre-Post";
pub const PREFERENCES_FILE_NAME: &str = "preferences.json";

/// Persisted GUI preferences. Missing or malformed files fall back to defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub theme: ThemePreference,
    pub outline_collapsed: bool,
    pub inspector_collapsed: bool,
    pub diagnostics_expanded: bool,
}

/// `~/Library/Application Support/rust-fem Pre-Post/preferences.json` for a given home directory.
pub fn preferences_path_for_home(home: &Path) -> PathBuf {
    home.join("Library")
        .join("Application Support")
        .join(APP_SUPPORT_FOLDER)
        .join(PREFERENCES_FILE_NAME)
}

/// Default preferences path derived from the current `HOME` directory.
pub fn default_preferences_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(preferences_path_for_home(Path::new(&home)))
}

/// JSON preference store at an injectable path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreferencesStore {
    path: PathBuf,
}

impl PreferencesStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn at_default_path() -> Option<Self> {
        default_preferences_path().map(Self::new)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Load preferences, returning defaults when the file is missing or invalid.
    pub fn load(&self) -> Preferences {
        let Ok(contents) = fs::read_to_string(&self.path) else {
            return Preferences::default();
        };
        serde_json::from_str(&contents).unwrap_or_default()
    }

    /// Persist preferences as pretty JSON, creating the parent directory as needed.
    pub fn save(&self, preferences: &Preferences) -> io::Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut json = serde_json::to_vec_pretty(preferences).map_err(io::Error::other)?;
        json.push(b'\n');
        let temporary = self.path.with_extension("json.tmp");
        fs::write(&temporary, json)?;
        fs::rename(&temporary, &self.path)
    }
}
