use std::fs::Permissions;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

pub(crate) fn resolve_app_paths() -> (Option<PathBuf>, Option<PathBuf>) {
    let Some(config_dir) = dirs::config_dir() else {
        eprintln!("Warning: No config directory found; running without persistence.");
        return (None, None);
    };
    let app_dir = config_dir.join("mdpane");
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    if let Err(err) = builder.create(&app_dir) {
        eprintln!(
            "Warning: Failed to create config directory {}: {err}; running without persistence.",
            app_dir.display()
        );
        return (None, None);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(err) = std::fs::set_permissions(&app_dir, Permissions::from_mode(0o700)) {
            eprintln!(
                "Warning: Failed to tighten permissions on {}: {err}; running without persistence.",
                app_dir.display()
            );
            return (None, None);
        }
    }

    (
        Some(app_dir.join("recent_files.json")),
        Some(app_dir.join("config.json")),
    )
}

pub(crate) fn read_bounded_utf8(path: &Path, max_bytes: u64) -> Option<String> {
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

fn write_atomic_with_perms(
    target: &Path,
    bytes: &[u8],
    default_file_name: &str,
    existing_perms: Option<Permissions>,
) -> std::io::Result<()> {
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    let file_name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(default_file_name);
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(".{file_name}.{}.{seq}.tmp", std::process::id()));

    let write_result = (|| -> std::io::Result<()> {
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        if let Some(perms) = existing_perms {
            let _ = file.set_permissions(perms);
        }
        drop(file);
        std::fs::rename(&tmp, target)?;
        Ok(())
    })();

    if write_result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    write_result
}

pub(crate) fn write_private_atomic(
    path: &Path,
    bytes: &[u8],
    default_file_name: &str,
) -> std::io::Result<()> {
    write_atomic_with_perms(path, bytes, default_file_name, None)
}

pub(crate) fn write_document_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let target = match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => std::fs::canonicalize(path)?,
        _ => path.to_path_buf(),
    };
    let existing_perms = std::fs::metadata(&target).ok().map(|m| m.permissions());
    write_atomic_with_perms(&target, bytes, "document.md", existing_perms)
}
