use url::Url;

use crate::language::{say, tr};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status {
    Choosing,
    Active,
    Cancelling,
    Cancelled,
    Completed,
    Failed,
}

#[derive(Clone, Debug)]
pub struct Download {
    pub token: u64,
    pub handle: Option<usize>,
    pub name: String,
    pub private: bool,
    pub status: Status,
}

#[derive(Default)]
pub struct Tracker {
    entries: Vec<Download>,
    next_token: u64,
}

impl Tracker {
    pub fn start(&mut self, handle: usize, private: bool) {
        self.next_token = self
            .next_token
            .checked_add(1)
            .expect("download ID exhausted");
        self.entries.push(Download {
            token: self.next_token,
            handle: Some(handle),
            name: tr("Download").into(),
            private,
            status: Status::Choosing,
        });
    }

    pub fn entries(&self) -> &[Download] {
        &self.entries
    }

    pub fn set_name(&mut self, handle: usize, name: String) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.handle == Some(handle)) {
            entry.name = name;
        }
    }

    pub fn activate(&mut self, handle: usize) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.handle == Some(handle)) {
            if entry.status == Status::Choosing {
                entry.status = Status::Active;
            }
        }
    }

    pub fn cancel(&mut self, token: u64) -> Option<usize> {
        let entry = self.entries.iter_mut().find(|entry| entry.token == token)?;
        if entry.status != Status::Active {
            return None;
        }
        entry.status = Status::Cancelling;
        entry.handle
    }

    pub fn finish(&mut self, handle: usize, status: Status) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.handle == Some(handle)) {
            entry.status = status;
            entry.handle = None;
        }
    }
}

pub fn label(entry: &Download, completed: i64, total: i64, indeterminate: bool) -> String {
    let name = if entry.private {
        tr("Private download")
    } else {
        &entry.name
    };
    let status = match entry.status {
        Status::Choosing => tr("Choose destination").to_owned(),
        Status::Active if !indeterminate && total > 0 => {
            let percent = (completed.max(0) as f64 / total as f64 * 100.0).clamp(0.0, 100.0);
            say!("{}% — Cancel", format!("{percent:.0}"))
        }
        Status::Active if completed >= 0 => say!("{} bytes — Cancel", completed),
        Status::Active => tr("In progress — Cancel").to_owned(),
        Status::Cancelling => tr("Cancelling").to_owned(),
        Status::Cancelled => tr("Cancelled").to_owned(),
        Status::Completed => tr("Completed").to_owned(),
        Status::Failed => tr("Failed").to_owned(),
    };
    format!("{name} — {status}")
}

pub fn ensure_new_destination(path: &std::path::Path) -> std::io::Result<()> {
    match std::fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Ok(_) => Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            tr("Choose a new filename; existing files are not overwritten."),
        )),
        Err(error) => Err(error),
    }
}

pub fn attachment(header: Option<&str>) -> bool {
    header
        .and_then(|value| value.split(';').next())
        .is_some_and(|value| value.trim().eq_ignore_ascii_case("attachment"))
}

pub fn allowed_download_url(value: &str) -> bool {
    crate::navigation::is_web(value)
        || value
            .strip_prefix("blob:")
            .is_some_and(crate::navigation::is_web)
        || Url::parse(value).is_ok_and(|url| url.scheme() == "data")
}

pub fn suggested_name(value: &str) -> String {
    let name = value.rsplit('/').next().unwrap_or("");
    let name: String = name.chars().filter(|c| !c.is_control()).take(200).collect();
    if name.trim().is_empty() || matches!(name.as_str(), "." | "..") {
        "download".to_owned()
    } else {
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifies_attachment_disposition() {
        assert!(attachment(Some(" Attachment ; filename=\"test.txt\"")));
        assert!(!attachment(Some("inline; filename=\"attachment\"")));
        assert!(!attachment(None));
    }

    #[test]
    fn limits_explicit_download_urls() {
        assert!(allowed_download_url("https://example.test/a"));
        assert!(allowed_download_url("blob:https://example.test/123"));
        assert!(allowed_download_url("data:text/plain,hello"));
        assert!(!allowed_download_url("blob:file:///etc/passwd"));
        assert!(!allowed_download_url("file:///etc/passwd"));
        assert!(!allowed_download_url("javascript:alert(1)"));
    }

    #[test]
    fn suggestions_are_single_safe_names() {
        assert_eq!(suggested_name("../../report.txt"), "report.txt");
        assert_eq!(suggested_name("../"), "download");
        assert_eq!(suggested_name(".."), "download");
        assert_eq!(suggested_name("a\nb.txt"), "ab.txt");
    }

    #[test]
    fn refuses_existing_destinations() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("download");
        assert!(ensure_new_destination(&path).is_ok());
        std::fs::write(&path, "original").unwrap();
        assert_eq!(
            ensure_new_destination(&path).unwrap_err().kind(),
            std::io::ErrorKind::AlreadyExists
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"original");
        #[cfg(unix)]
        {
            let link = dir.path().join("link");
            std::os::unix::fs::symlink(dir.path().join("missing"), &link).unwrap();
            assert_eq!(
                ensure_new_destination(&link).unwrap_err().kind(),
                std::io::ErrorKind::AlreadyExists
            );
        }
    }

    #[test]
    fn tracks_transfers_cancellation_and_terminal_states() {
        let mut tracker = Tracker::default();
        tracker.start(10, false);
        tracker.start(20, true);
        tracker.set_name(10, "report.txt".into());
        tracker.activate(10);
        assert_eq!(tracker.cancel(1), Some(10));
        assert_eq!(tracker.cancel(1), None);
        tracker.finish(10, Status::Cancelled);
        tracker.finish(10, Status::Completed);
        assert_eq!(tracker.entries()[0].status, Status::Cancelled);
        tracker.activate(20);
        tracker.finish(20, Status::Completed);
        assert_eq!(tracker.entries()[1].status, Status::Completed);
        tracker.start(10, false);
        assert_eq!(tracker.entries()[2].token, 3);
    }

    #[test]
    fn formats_progress_and_masks_private_names() {
        let entry = Download {
            token: 1,
            handle: Some(1),
            name: "secret.txt".into(),
            private: true,
            status: Status::Active,
        };
        assert_eq!(
            label(&entry, 5, 10, false),
            "Private download — 50% — Cancel"
        );
        assert_eq!(
            label(&entry, 20, -1, true),
            "Private download — 20 bytes — Cancel"
        );
        assert_eq!(
            label(&entry, 50, 10, false),
            "Private download — 100% — Cancel"
        );
    }
}
