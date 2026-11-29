use std::collections::VecDeque;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::is_unc_or_device_path;

const MAX_RECENT: usize = 10;
const MAX_RECENT_BYTES: u64 = 256 * 1024;

static TMP_SEQ: AtomicU64 = AtomicU64::new(1);
static SAVE_STATE: Mutex<u64> = Mutex::new(0);

#[derive(Default, Clone)]
pub(crate) struct RecentFiles {
    pub(crate) entries: VecDeque<PathBuf>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct RecentFilesFile {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    files: Vec<PathBuf>,
}

fn read_bounded_utf8(path: &Path, max_bytes: u64) -> Option<String> {
    let pre_meta = std::fs::metadata(path).ok()?;
    if !pre_meta.is_file() || pre_meta.len() > max_bytes {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > max_bytes {
        return None;
    }
    let mut buf = Vec::with_capacity(meta.len() as usize);
    file.take(max_bytes + 1).read_to_end(&mut buf).ok()?;
    if buf.len() as u64 > max_bytes {
        return None;
    }
    String::from_utf8(buf).ok()
}

impl RecentFiles {
    pub(crate) fn touch(&mut self, path: PathBuf) {
        if is_unc_or_device_path(&path) {
            return;
        }
        let path = std::fs::canonicalize(&path).unwrap_or(path);
        if is_unc_or_device_path(&path) {
            return;
        }
        if let Some(pos) = self.entries.iter().position(|p| p == &path) {
            self.entries.remove(pos);
        }
        self.entries.push_front(path);
        self.entries.truncate(MAX_RECENT);
    }

    fn remove_missing(&mut self) {
        self.entries.retain(|p| {
            !is_unc_or_device_path(p) && std::fs::metadata(p).is_ok_and(|meta| meta.is_file())
        });
    }

    pub(crate) fn remove(&mut self, path: &Path) {
        self.entries.retain(|p| p != path);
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
        for entry in file.files {
            if is_unc_or_device_path(&entry) || deduped.contains(&entry) {
                continue;
            }
            if std::fs::metadata(&entry).is_ok_and(|meta| meta.is_file()) {
                deduped.push_back(entry);
                if deduped.len() >= MAX_RECENT {
                    break;
                }
            }
        }
        let mut recent = Self { entries: deduped };
        recent.remove_missing();
        recent
    }

    pub(crate) fn save_seq(&self, path: &Path, seq: u64) -> std::io::Result<()> {
        let mut last_seq = SAVE_STATE.lock().unwrap_or_else(|e| e.into_inner());
        if seq <= *last_seq {
            return Ok(());
        }

        let file = RecentFilesFile {
            version: 1,
            files: self.entries.iter().cloned().collect(),
        };
        let json = serde_json::to_string_pretty(&file).map_err(std::io::Error::other)?;
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("recent_files.json");
        let tmp_seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = parent.join(format!(".{file_name}.{}.{tmp_seq}.tmp", std::process::id()));

        let write_result = (|| -> std::io::Result<()> {
            let mut opts = std::fs::OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            let mut f = opts.open(&tmp)?;
            f.write_all(json.as_bytes())?;
            f.sync_all()?;
            drop(f);
            std::fs::rename(&tmp, path)?;
            Ok(())
        })();

        if let Err(err) = write_result {
            let _ = std::fs::remove_file(&tmp);
            return Err(err);
        }

        *last_seq = seq;
        Ok(())
    }
}
