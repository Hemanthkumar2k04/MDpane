use std::io::{Read as _, Write as _};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

pub(crate) const DEFAULT_EDITOR_FONT_FAMILY: &str = "JetBrains Mono";
pub(crate) const DEFAULT_EDITOR_FONT_SIZE: f32 = 14.0;
pub(crate) const MIN_EDITOR_FONT_SIZE: f32 = 10.0;
pub(crate) const MAX_EDITOR_FONT_SIZE: f32 = 32.0;

const MAX_CONFIG_BYTES: u64 = 64 * 1024;
const MAX_FONT_FAMILY_BYTES: usize = 256;

static TMP_SEQ: AtomicU64 = AtomicU64::new(1);
static SAVE_STATE: Mutex<u64> = Mutex::new(0);

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct EditorConfig {
    #[serde(default = "default_editor_font_family")]
    pub(crate) font_family: String,
    #[serde(default = "default_editor_font_size")]
    pub(crate) font_size: f32,
}

impl Default for EditorConfig {
    fn default() -> Self {
        Self {
            font_family: default_editor_font_family(),
            font_size: default_editor_font_size(),
        }
    }
}

fn default_editor_font_family() -> String {
    DEFAULT_EDITOR_FONT_FAMILY.to_string()
}

fn default_editor_font_size() -> f32 {
    DEFAULT_EDITOR_FONT_SIZE
}

#[derive(Default, Clone)]
pub(crate) struct AppConfig {
    pub(crate) editor: EditorConfig,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ConfigFile {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    editor: EditorConfig,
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

impl AppConfig {
    pub(crate) fn load(path: &Path) -> Self {
        let Some(text) = read_bounded_utf8(path, MAX_CONFIG_BYTES) else {
            return Self::default();
        };
        let Ok(mut file) = serde_json::from_str::<ConfigFile>(&text) else {
            return Self::default();
        };
        if file.version > 1 {
            return Self::default();
        }
        let family_trimmed = file.editor.font_family.trim();
        if family_trimmed.is_empty()
            || family_trimmed.len() > MAX_FONT_FAMILY_BYTES
            || family_trimmed.chars().any(char::is_control)
        {
            file.editor.font_family = default_editor_font_family();
        }
        if !file.editor.font_size.is_finite() {
            file.editor.font_size = default_editor_font_size();
        }
        file.editor.font_size = file
            .editor
            .font_size
            .clamp(MIN_EDITOR_FONT_SIZE, MAX_EDITOR_FONT_SIZE);

        Self {
            editor: file.editor,
        }
    }

    pub(crate) fn save_seq(&self, path: &Path, seq: u64) -> std::io::Result<()> {
        let mut last_seq = SAVE_STATE.lock().unwrap_or_else(|e| e.into_inner());
        if seq <= *last_seq {
            return Ok(());
        }

        let file = ConfigFile {
            version: 1,
            editor: self.editor.clone(),
        };
        let json = serde_json::to_string_pretty(&file).map_err(std::io::Error::other)?;
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("config.json");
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
