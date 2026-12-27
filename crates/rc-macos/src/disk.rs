//! How much disk space a folder takes.

use std::collections::HashSet;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

/// Bytes on disk below `folder`. Links are not followed, and a file with two
/// names, as WebKit's cache uses them, counts once.
pub fn used(folder: &Path) -> u64 {
    let mut seen = HashSet::new();
    let mut folders = vec![folder.to_owned()];
    let mut total = 0;
    while let Some(folder) = folders.pop() {
        // Files come and go while the browser runs, so gaps are not errors.
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let Ok(found) = entry.metadata() else {
                continue;
            };
            if found.is_dir() {
                folders.push(entry.path());
            } else if found.nlink() < 2 || seen.insert((found.dev(), found.ino())) {
                total += found.blocks() * 512;
            }
        }
    }
    total
}

pub fn label(bytes: u64) -> String {
    let megabytes = bytes as f64 / 1e6;
    if megabytes >= 1000.0 {
        format!("{:.1} GB", megabytes / 1000.0)
    } else if megabytes >= 10.0 {
        format!("{megabytes:.0} MB")
    } else if bytes == 0 {
        "0 MB".into()
    } else {
        format!("{:.1} MB", megabytes.max(0.1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_every_file_once_and_follows_no_links() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("big"), vec![1; 400_000]).unwrap();
        let cache = dir.path().join("cache/deep");
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(cache.join("a"), vec![1; 100_000]).unwrap();
        std::fs::hard_link(cache.join("a"), cache.join("b")).unwrap();
        std::os::unix::fs::symlink(outside.path(), cache.join("link")).unwrap();
        let size = used(dir.path());
        assert!((100_000..150_000).contains(&size), "{size}");
        assert_eq!(used(&dir.path().join("missing")), 0);
    }

    #[test]
    fn labels_are_short() {
        for (bytes, text) in [
            (0, "0 MB"),
            (4096, "0.1 MB"),
            (2_340_000, "2.3 MB"),
            (412_000_000, "412 MB"),
            (1_260_000_000, "1.3 GB"),
        ] {
            assert_eq!(label(bytes), text);
        }
    }
}
