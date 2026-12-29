//! Bundled Example mapping, resource resolution and copy-to-working-directory.
//!
//! Packaged macOS builds ship the example directories under
//! `<App>.app/Contents/Resources/examples/<name>`. Development builds fall back
//! to the repository `examples/` directory. `Open Example` always copies an
//! example to a user-writable directory before opening it; the bundled
//! resource directory is never modified.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// One bundled example shipped with the desktop Pre/Post Processor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BundledExample {
    pub name: &'static str,
    pub description: &'static str,
}

/// The three lightweight GUI examples packaged into the `.app` resources.
pub const BUNDLED_EXAMPLES: [BundledExample; 3] = [
    BundledExample {
        name: "cantilever_q4",
        description: "2D Quad4 悬臂梁 · 线性静力",
    },
    BundledExample {
        name: "stp_plate_2d",
        description: "2D STP plate · Gmsh Mesh 生成",
    },
    BundledExample {
        name: "stp_box_3d",
        description: "3D STP box · Gmsh 3D Tet4",
    },
];

/// Resolved examples resource root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BundledExamples {
    root: PathBuf,
}

impl BundledExamples {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// Resolve packaged resources first, then fall back to the repository
    /// `examples/` directory used by development builds.
    pub fn from_environment() -> Self {
        Self::new(default_examples_root())
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Directory for a bundled example, when the resource exists.
    pub fn dir(&self, name: &str) -> Option<PathBuf> {
        BUNDLED_EXAMPLES
            .iter()
            .find(|example| example.name == name)?;
        let dir = self.root.join(name);
        dir.is_dir().then_some(dir)
    }
}

/// `Contents/Resources/examples` derived from a macOS executable path.
pub fn packaged_examples_root_for_exe(exe: &Path) -> Option<PathBuf> {
    let macos_dir = exe.parent()?;
    let contents_dir = macos_dir.parent()?;
    let resources = contents_dir.join("Resources").join("examples");
    resources.is_dir().then_some(resources)
}

/// Repository development examples directory.
pub fn dev_examples_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples")
}

/// Packaged resource root when running from a bundle, else the dev fallback.
pub fn default_examples_root() -> PathBuf {
    if let Ok(exe) = std::env::current_exe()
        && let Some(root) = packaged_examples_root_for_exe(&exe)
    {
        return root;
    }
    dev_examples_root()
}

/// `~/Documents/rust-fem/examples` for a home directory.
pub fn examples_destination_root_for_home(home: &Path) -> PathBuf {
    home.join("Documents").join("rust-fem").join("examples")
}

/// Default user-writable examples destination derived from `HOME`.
pub fn default_examples_destination_root() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(examples_destination_root_for_home(Path::new(&home)))
}

/// Replace `destination` with a recursive copy of `source`.
///
/// Used both for the first copy and for `Copy fresh`; the source tree is only
/// read and is never modified.
pub fn copy_example_tree(source: &Path, destination: &Path) -> io::Result<()> {
    if !source.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!(
                "example resource directory '{}' does not exist",
                source.display()
            ),
        ));
    }
    if destination.is_dir() {
        fs::remove_dir_all(destination)?;
    } else if destination.exists() {
        fs::remove_file(destination)?;
    }
    copy_dir_recursive(source, destination)
}

fn copy_dir_recursive(source: &Path, destination: &Path) -> io::Result<()> {
    fs::create_dir_all(destination)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let target = destination.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_recursive(&entry.path(), &target)?;
        } else if file_type.is_file() {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}
