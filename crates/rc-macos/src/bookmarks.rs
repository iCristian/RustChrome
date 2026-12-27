use std::io;
use std::path::Path;

use rc_core::store::{self, Bookmark};

pub fn load(path: &Path) -> io::Result<Vec<Bookmark>> {
    match store::load_bookmarks_from(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        result => result,
    }
}

pub fn save(path: &Path, title: &str, url: &str) -> io::Result<()> {
    let mut bookmarks = load(path)?;
    if let Some(bookmark) = bookmarks.iter_mut().find(|bookmark| bookmark.url == url) {
        bookmark.title = title.to_owned();
    } else {
        bookmarks.push(Bookmark {
            title: title.to_owned(),
            url: url.to_owned(),
        });
    }
    store::save_bookmarks_to(path, &bookmarks)
}

pub fn contains(path: &Path, url: &str) -> io::Result<bool> {
    Ok(load(path)?.iter().any(|bookmark| bookmark.url == url))
}

pub fn remove(path: &Path, url: &str) -> io::Result<()> {
    let mut bookmarks = load(path)?;
    bookmarks.retain(|bookmark| bookmark.url != url);
    store::save_bookmarks_to(path, &bookmarks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_updates_and_reopens_bookmarks() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bookmarks.json");
        assert!(load(&path).unwrap().is_empty());
        save(&path, "First", "https://example.com/").unwrap();
        save(&path, "Updated", "https://example.com/").unwrap();
        let entries = load(&path).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].title, "Updated");
        assert_eq!(entries[0].url, "https://example.com/");
    }

    #[test]
    fn does_not_overwrite_unreadable_bookmarks() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bookmarks.json");
        std::fs::write(&path, "bad json").unwrap();
        assert_eq!(
            save(&path, "Title", "https://example.com/")
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "bad json");
    }

    #[test]
    fn removes_only_the_requested_bookmark() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bookmarks.json");
        save(&path, "A", "https://a.example/").unwrap();
        save(&path, "B", "https://b.example/").unwrap();
        remove(&path, "https://a.example/").unwrap();
        assert!(!contains(&path, "https://a.example/").unwrap());
        assert!(contains(&path, "https://b.example/").unwrap());
    }
}
