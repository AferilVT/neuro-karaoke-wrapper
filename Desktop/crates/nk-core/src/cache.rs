//! Small whole-file caches. Writes are atomic (temp file + rename), so a crash mid-write
//! leaves either the old file or the new one, never a torn mix.
use crate::NkError;
use std::path::Path;

pub fn read(path: &Path) -> Option<Vec<u8>> {
    std::fs::read(path).ok()
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), NkError> {
    write(path, bytes, false)
}

/// `write_atomic` for secrets: on Linux and macOS only the user can read the file, from the
/// moment it exists. (On Windows the profile folder already keeps other users out.)
pub fn write_private(path: &Path, bytes: &[u8]) -> Result<(), NkError> {
    write(path, bytes, true)
}

fn write(path: &Path, bytes: &[u8], private: bool) -> Result<(), NkError> {
    let io = |e: std::io::Error| NkError::Io(format!("cache write {}: {e}", path.display()));
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(io)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = std::path::PathBuf::from(tmp);
    if private {
        // A leftover temp file would keep its old permissions.
        let _ = std::fs::remove_file(&tmp);
    }
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create(true).truncate(true);
    #[cfg(unix)]
    if private {
        std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    }
    open.open(&tmp).and_then(|mut f| std::io::Write::write_all(&mut f, bytes)).map_err(io)?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        io(e)
    })
}

/// Bytes on disk of those `files` that exist.
pub fn total_size(files: &[std::path::PathBuf]) -> u64 {
    files.iter().filter_map(|f| std::fs::metadata(f).ok()).map(|m| m.len()).sum()
}

/// Deletes those `files` that exist (only these: the cache dir may also hold settings).
pub fn remove_all(files: &[std::path::PathBuf]) -> Result<(), NkError> {
    for f in files {
        match std::fs::remove_file(f) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(NkError::Io(e.to_string())),
            _ => {}
        }
    }
    Ok(())
}

/// "640 KB", "3.3 MB".
pub fn size_label(bytes: u64) -> String {
    const MB: u64 = 1024 * 1024;
    if bytes < MB {
        format!("{} KB", bytes.div_ceil(1024))
    } else {
        format!("{:.1} MB", bytes as f64 / MB as f64)
    }
}
