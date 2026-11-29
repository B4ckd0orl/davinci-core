//! One durability helper: settings and cache stamps must survive a power cut.
//! `fs::write` + `fs::rename` alone can persist the rename without the data on disk; the pattern
//! used here (temp file beside the destination, fsync, rename) is the one `save_self_copy` already
//! proved in main.rs.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// `path` with `.tmp` appended, in the same directory (so the rename stays on one filesystem).
fn temp_of(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".tmp");
    PathBuf::from(name)
}

/// Writes `bytes` to `path` atomically and durably: a reader sees either the old contents or the
/// complete new ones, never a truncated file. A failed write leaves no temp file behind.
pub fn write_durable(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = temp_of(path);
    let written = (|| -> io::Result<()> {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durable_write_replaces_the_previous_contents_and_leaves_no_temp_file() {
        let dir = std::env::temp_dir().join(format!("davinci-fsutil-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("stamp");
        write_durable(&path, b"first").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"first");
        write_durable(&path, b"second").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"second");
        assert!(!temp_of(&path).exists());
        let entries: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(entries.len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn durable_write_creates_missing_parents_and_reports_missing_destinations() {
        let dir = std::env::temp_dir().join(format!("davinci-fsutil-nested-{}", std::process::id()));
        let path = dir.join("a").join("b").join(".done");
        assert!(write_durable(&path, b"x").is_err());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        write_durable(&path, b"x").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"x");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
