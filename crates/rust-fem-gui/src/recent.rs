//! GUI-local Recent Case persistence.
//!
//! Recent Analysis Case paths live in
//! `~/Library/Application Support/rust-fem Pre-Post/recent.json`.
//! `RecentStore` accepts an explicit path so tests can use a temporary
//! directory. Paths are deduplicated, newest first, capped at 8 entries and
//! pruned when the `case.json` file no longer exists.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::preferences::APP_SUPPORT_FOLDER;

pub const RECENT_FILE_NAME: &str = "recent.json";
pub const MAX_RECENT_CASES: usize = 8;

/// `~/Library/Application Support/rust-fem Pre-Post/recent.json` for a home directory.
pub fn recent_path_for_home(home: &Path) -> PathBuf {
    home.join("Library")
        .join("Application Support")
        .join(APP_SUPPORT_FOLDER)
        .join(RECENT_FILE_NAME)
}

/// Default recent-case path derived from the current `HOME` directory.
pub fn default_recent_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(recent_path_for_home(Path::new(&home)))
}

/// Filter missing files, remove duplicates preserving order, and cap at 8.
pub fn normalize_recent_paths(paths: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut normalized = Vec::new();
    for path in paths {
        if !path.is_file() || normalized.contains(&path) {
            continue;
        }
        normalized.push(path);
        if normalized.len() == MAX_RECENT_CASES {
            break;
        }
    }
    normalized
}

/// Insert `path` at the front of `paths`, moving an existing entry to the
/// front and trimming the result to [`MAX_RECENT_CASES`].
pub fn record_recent_path(paths: &mut Vec<PathBuf>, path: &Path) {
    paths.retain(|existing| existing != path);
    paths.insert(0, path.to_path_buf());
    paths.truncate(MAX_RECENT_CASES);
}

/// JSON Recent Case store at an injectable path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentStore {
    path: PathBuf,
}

impl RecentStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn at_default_path() -> Option<Self> {
        default_recent_path().map(Self::new)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn read_raw(&self) -> Option<Vec<PathBuf>> {
        let contents = fs::read_to_string(&self.path).ok()?;
        serde_json::from_str::<Vec<PathBuf>>(&contents).ok()
    }

    /// Load normalized recent cases without writing the pruned list back.
    pub fn load(&self) -> Vec<PathBuf> {
        self.read_raw()
            .map(normalize_recent_paths)
            .unwrap_or_default()
    }

    /// Load normalized recent cases and persist the pruned list when it
    /// changed (for example after a case file was deleted or moved).
    pub fn load_and_prune(&self) -> Vec<PathBuf> {
        let Some(raw) = self.read_raw() else {
            return Vec::new();
        };
        let normalized = normalize_recent_paths(raw.clone());
        if normalized != raw {
            let _ = self.save(&normalized);
        }
        normalized
    }

    /// Persist the recent list as pretty JSON, creating the parent directory.
    pub fn save(&self, paths: &[PathBuf]) -> io::Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let strings: Vec<String> = paths
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
        let mut json = serde_json::to_vec_pretty(&strings).map_err(io::Error::other)?;
        json.push(b'\n');
        let temporary = self.path.with_extension("json.tmp");
        fs::write(&temporary, json)?;
        fs::rename(&temporary, &self.path)
    }

    /// Record `path` at the front of `paths` and persist the updated list.
    pub fn record(&self, paths: &mut Vec<PathBuf>, path: &Path) -> io::Result<()> {
        record_recent_path(paths, path);
        self.save(paths)
    }

    /// Clear all recent cases and persist an empty list.
    pub fn clear(&self) -> io::Result<()> {
        self.save(&[])
    }
}
