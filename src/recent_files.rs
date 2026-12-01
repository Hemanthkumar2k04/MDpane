use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use crate::paths::is_unc_or_device_path;
use crate::storage::{read_bounded_utf8, write_private_atomic};

const MAX_RECENT: usize = 10;
const MAX_RECENT_BYTES: u64 = 256 * 1024;

static SAVE_STATE: Mutex<u64> = Mutex::new(0);

#[derive(Clone, Debug)]
pub(crate) struct RecentEntry {
    pub(crate) path: PathBuf,
    pub(crate) modified: Option<SystemTime>,
}

#[derive(Default, Clone)]
pub(crate) struct RecentFiles {
    pub(crate) entries: VecDeque<RecentEntry>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct RecentFilesFile {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    files: Vec<PathBuf>,
}

pub(crate) fn file_modified_time(path: &Path) -> Option<SystemTime> {
    if is_unc_or_device_path(path) {
        return None;
    }
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    meta.modified().ok()
}

impl RecentFiles {
    pub(crate) fn touch(&mut self, path: PathBuf, modified: Option<SystemTime>) {
        if is_unc_or_device_path(&path) {
            return;
        }
        let path = std::fs::canonicalize(&path).unwrap_or(path);
        if is_unc_or_device_path(&path) {
            return;
        }
        let modified = modified.or_else(|| file_modified_time(&path));
        if let Some(pos) = self.entries.iter().position(|e| e.path == path) {
            self.entries.remove(pos);
        }
        self.entries.push_front(RecentEntry { path, modified });
        self.entries.truncate(MAX_RECENT);
    }

    pub(crate) fn update_modified(&mut self, path: &Path, modified: Option<SystemTime>) {
        if is_unc_or_device_path(path) {
            return;
        }
        let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|e| e.path == canonical || e.path == path)
        {
            entry.modified = modified;
        }
    }

    pub(crate) fn remove(&mut self, path: &Path) {
        self.entries.retain(|e| e.path != path);
    }

    pub(crate) fn load(path: &Path) -> Self {
        let Some(text) = read_bounded_utf8(path, MAX_RECENT_BYTES) else {
            return Self::default();
        };
        let Ok(file) = serde_json::from_str::<RecentFilesFile>(&text) else {
            return Self::default();
        };
        if file.version > 1 {
            return Self::default();
        }
        let mut deduped = VecDeque::with_capacity(MAX_RECENT);
        for entry_path in file.files {
            if is_unc_or_device_path(&entry_path)
                || deduped.iter().any(|e: &RecentEntry| e.path == entry_path)
            {
                continue;
            }
            if let Ok(meta) = std::fs::metadata(&entry_path)
                && meta.is_file()
            {
                deduped.push_back(RecentEntry {
                    path: entry_path,
                    modified: meta.modified().ok(),
                });
                if deduped.len() >= MAX_RECENT {
                    break;
                }
            }
        }
        Self { entries: deduped }
    }

    pub(crate) fn save_seq(&self, path: &Path, seq: u64) -> std::io::Result<()> {
        let mut last_seq = SAVE_STATE.lock().unwrap_or_else(|e| e.into_inner());
        if seq <= *last_seq {
            return Ok(());
        }

        let file = RecentFilesFile {
            version: 1,
            files: self.entries.iter().map(|e| e.path.clone()).collect(),
        };
        let json = serde_json::to_string_pretty(&file).map_err(std::io::Error::other)?;
        write_private_atomic(path, json.as_bytes(), "recent_files.json")?;

        *last_seq = seq;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::RecentFiles;

    #[::core::prelude::rust_2024::test]
    fn caches_os_mtime_in_memory_without_changing_json_schema() {
        let temp_root =
            std::env::temp_dir().join(format!("mdpane-recent-test-{}", std::process::id()));
        std::fs::create_dir_all(&temp_root).unwrap();

        let doc = temp_root.join("notes.md");
        std::fs::write(&doc, b"# hello").unwrap();
        let recent_json = temp_root.join("recent_files.json");

        let mut recent = RecentFiles::default();
        recent.touch(doc.clone(), None);
        assert_eq!(recent.entries.len(), 1);
        assert!(recent.entries[0].modified.is_some());

        recent.save_seq(&recent_json, 1).unwrap();
        let saved_text = std::fs::read_to_string(&recent_json).unwrap();
        assert!(!saved_text.contains("modified"));

        let reloaded = RecentFiles::load(&recent_json);
        assert_eq!(reloaded.entries.len(), 1);
        assert_eq!(
            reloaded.entries[0].path,
            std::fs::canonicalize(&doc).unwrap()
        );
        assert!(reloaded.entries[0].modified.is_some());

        let _ = std::fs::remove_dir_all(&temp_root);
    }
}
