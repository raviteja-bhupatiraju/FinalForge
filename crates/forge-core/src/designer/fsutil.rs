//! File writing for the designer's files (DESIGN-07).

use std::path::Path;

/// Writes `data` to `path` through a temporary file in the same folder and a
/// rename (see `ccl::fsutil::write_atomic`, the one helper for all of them).
pub(crate) fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    ccl::fsutil::write_atomic(path, data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_atomic_replaces_and_leaves_no_temp() {
        let dir = std::env::temp_dir().join(format!("ff-design07-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("form.rfm");
        write_atomic(&f, b"first").unwrap();
        write_atomic(&f, b"second").unwrap();
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "second");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
