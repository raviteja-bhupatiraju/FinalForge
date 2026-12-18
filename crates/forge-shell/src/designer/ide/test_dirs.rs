//! A scratch directory for tests that is removed when it goes out of scope,
//! also when an assert fails first.

use std::path::{Path, PathBuf};

pub struct TempDir(PathBuf);

impl TempDir {
    /// A fresh, empty directory named after `tag` and the process.
    pub fn new(tag: &str) -> Self {
        let path = std::env::temp_dir().join(format!("ff_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
