use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use fs2::FileExt;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Visit {
    pub title: String,
    pub url: String,
    pub visited_at: u64,
}

pub fn path() -> PathBuf {
    rc_core::data_dir().join("macos-history.jsonl")
}

fn read_entries(file: &File) -> io::Result<Vec<Visit>> {
    let mut entries = Vec::new();
    let mut reader = BufReader::new(file);
    loop {
        let mut line = Vec::new();
        if reader.read_until(b'\n', &mut line)? == 0 {
            break;
        }
        let number = entries.len() + 1;
        if !line.ends_with(b"\n") {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("incomplete history entry at line {number}"),
            ));
        }
        let entry = serde_json::from_slice(&line).map_err(|error| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("invalid history entry at line {number}: {error}"),
            )
        })?;
        entries.push(entry);
    }
    Ok(entries)
}

pub fn load(path: &Path) -> io::Result<Vec<Visit>> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    FileExt::lock_shared(&file)?;
    read_entries(&file)
}

pub fn record(path: &Path, title: &str, url: &str) -> io::Result<()> {
    let visited_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_secs();
    append(
        path,
        &Visit {
            title: title.to_owned(),
            url: url.to_owned(),
            visited_at,
        },
    )
}

pub fn clear_if_confirmed(path: &Path, confirmed: bool) -> io::Result<()> {
    if !confirmed {
        return Ok(());
    }
    let file = match OpenOptions::new().read(true).write(true).open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    file.lock_exclusive()?;
    file.set_len(0)?;
    file.sync_data()
}

fn append(path: &Path, visit: &Visit) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.read(true).append(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.lock_exclusive()?;
    read_entries(&file)?;
    let mut entry = serde_json::to_vec(visit)?;
    entry.push(b'\n');
    file.write_all(&entry)?;
    file.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rc_core::store::{load_bookmarks_from, save_bookmarks_to, Bookmark};

    #[test]
    fn history_persists_multiple_visits_and_rejects_corruption() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.jsonl");
        assert!(load(&path).unwrap().is_empty());
        record(&path, "First", "https://example.com/").unwrap();
        record(&path, "Second", "https://example.org/").unwrap();
        let entries = load(&path).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].title, "First");
        assert_eq!(entries[1].url, "https://example.org/");
        std::fs::write(&path, b"broken\n").unwrap();
        assert_eq!(load(&path).unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert_eq!(
            record(&path, "New", "https://example.net/")
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"broken\n");
        std::fs::write(
            &path,
            br#"{"title":"t","url":"https://a.test","visited_at":1}"#,
        )
        .unwrap();
        assert_eq!(load(&path).unwrap_err().kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn concurrent_visits_are_not_lost() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.jsonl");
        let workers: Vec<_> = (0..4)
            .map(|worker| {
                let path = path.clone();
                std::thread::spawn(move || {
                    for index in 0..10 {
                        record(
                            &path,
                            "Visit",
                            &format!("https://example.test/{worker}/{index}"),
                        )
                        .unwrap();
                    }
                })
            })
            .collect();
        for worker in workers {
            worker.join().unwrap();
        }
        assert_eq!(load(&path).unwrap().len(), 40);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o077,
                0
            );
        }
    }

    #[test]
    fn clearing_history_removes_existing_entries_and_allows_new_visits() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.jsonl");
        clear_if_confirmed(&path, true).unwrap();
        assert!(!path.exists());
        record(&path, "Old", "https://old.example/").unwrap();
        clear_if_confirmed(&path, false).unwrap();
        assert_eq!(load(&path).unwrap().len(), 1);
        clear_if_confirmed(&path, true).unwrap();
        assert!(load(&path).unwrap().is_empty());
        record(&path, "New", "https://new.example/").unwrap();
        let entries = load(&path).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].url, "https://new.example/");
    }

    #[test]
    fn shared_bookmark_store_roundtrips_and_reports_invalid_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bookmarks.json");
        let bookmarks = vec![Bookmark {
            title: "Example".into(),
            url: "https://example.com/".into(),
        }];
        save_bookmarks_to(&path, &bookmarks).unwrap();
        assert_eq!(load_bookmarks_from(&path).unwrap(), bookmarks);
        std::fs::write(&path, "not json").unwrap();
        assert_eq!(
            load_bookmarks_from(&path).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }
}
