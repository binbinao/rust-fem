use std::path::Path;

use crate::error::FemError;

/// Write `text` to `path`, creating missing parent directories first.
pub(crate) fn write_text_file(path: &Path, text: &str) -> Result<(), FemError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, text).map_err(|e| {
        FemError::Io(std::io::Error::new(
            e.kind(),
            format!("failed to write '{}': {e}", path.display()),
        ))
    })?;
    Ok(())
}
