use std::path::{Path, PathBuf};

use gpui_kit::{ImageSource, Resource, SharedUri};

use crate::paths::{
    has_non_drive_uri_scheme, is_unc_or_device_path, is_unc_or_device_raw, parse_file_uri,
    percent_decode_utf8,
};

const MAX_IMAGE_BYTES: u64 = 32 * 1024 * 1024;
const BLOCKED_IMAGE_URI: &str = "mdpane-blocked://invalid";

pub(super) fn sanitize_external_url(url: &str) -> Option<&str> {
    let trimmed = url.trim();
    if trimmed.is_empty()
        || trimmed
            .chars()
            .any(|c| c.is_ascii_control() || c.is_whitespace())
    {
        return None;
    }

    let rest = if let Some(prefix) = trimmed.get(..8)
        && prefix.eq_ignore_ascii_case("https://")
    {
        &trimmed[8..]
    } else if let Some(prefix) = trimmed.get(..7)
        && prefix.eq_ignore_ascii_case("http://")
    {
        &trimmed[7..]
    } else {
        return None;
    };

    if rest.is_empty() || rest.starts_with('/') {
        return None;
    }
    Some(trimmed)
}

fn strip_query_and_fragment(raw: &str) -> &str {
    let without_fragment = raw.split('#').next().unwrap_or(raw);
    without_fragment
        .split('?')
        .next()
        .unwrap_or(without_fragment)
}

fn is_restricted_system_path(path: &Path) -> bool {
    if is_unc_or_device_path(path) {
        return true;
    }
    #[cfg(unix)]
    {
        if path.starts_with("/dev") || path.starts_with("/proc") || path.starts_with("/sys") {
            return true;
        }
    }
    false
}

fn validate_local_image_file(path: &Path) -> Option<PathBuf> {
    if is_restricted_system_path(path) {
        return None;
    }

    // Inspect symlink target before following it so a local symlink cannot redirect to a UNC share.
    if let Ok(link_meta) = std::fs::symlink_metadata(path)
        && link_meta.file_type().is_symlink()
    {
        let link_target = std::fs::read_link(path).ok()?;
        if is_restricted_system_path(&link_target) {
            return None;
        }
    }

    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_IMAGE_BYTES {
        return None;
    }

    let canonical = std::fs::canonicalize(path).ok()?;
    if is_restricted_system_path(&canonical) {
        return None;
    }
    let canonical_meta = std::fs::metadata(&canonical).ok()?;
    if !canonical_meta.is_file() || canonical_meta.len() > MAX_IMAGE_BYTES {
        return None;
    }

    Some(canonical)
}

fn join_base_dir(base_dir: Option<&Path>, raw: &str) -> Option<PathBuf> {
    if raw.is_empty() || raw.contains('\0') || is_unc_or_device_raw(raw) {
        return None;
    }
    let candidate = Path::new(raw);
    if is_unc_or_device_path(candidate) {
        return None;
    }
    if candidate.is_absolute() {
        Some(candidate.to_path_buf())
    } else {
        base_dir.map(|base| base.join(candidate))
    }
}

fn resolve_local_image_path(raw: &str, base_dir: Option<&Path>) -> Option<PathBuf> {
    if let Some(candidate) = join_base_dir(base_dir, raw)
        && let Some(valid) = validate_local_image_file(&candidate)
    {
        return Some(valid);
    }

    if let Some(decoded) = percent_decode_utf8(raw)
        && decoded != raw
        && let Some(candidate) = join_base_dir(base_dir, &decoded)
        && let Some(valid) = validate_local_image_file(&candidate)
    {
        return Some(valid);
    }

    let stripped = strip_query_and_fragment(raw);
    if stripped != raw {
        if let Some(candidate) = join_base_dir(base_dir, stripped)
            && let Some(valid) = validate_local_image_file(&candidate)
        {
            return Some(valid);
        }
        if let Some(decoded) = percent_decode_utf8(stripped)
            && let Some(candidate) = join_base_dir(base_dir, &decoded)
            && let Some(valid) = validate_local_image_file(&candidate)
        {
            return Some(valid);
        }
    }

    None
}

fn blocked_image_source() -> ImageSource {
    ImageSource::Resource(Resource::Uri(SharedUri::from(BLOCKED_IMAGE_URI)))
}

pub(super) fn resolve_markdown_image_source(
    uri: &SharedUri,
    base_dir: Option<&Path>,
) -> ImageSource {
    let raw = uri.as_ref().trim();
    if raw.is_empty() || raw.contains('\0') || is_unc_or_device_raw(raw) {
        return blocked_image_source();
    }

    if raw
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("file://"))
    {
        if let Some(path) = parse_file_uri(raw)
            && let Some(valid) = validate_local_image_file(&path)
        {
            return ImageSource::from(valid);
        }
        let stripped = strip_query_and_fragment(raw);
        if stripped != raw
            && let Some(path) = parse_file_uri(stripped)
            && let Some(valid) = validate_local_image_file(&path)
        {
            return ImageSource::from(valid);
        }
        return blocked_image_source();
    }

    if has_non_drive_uri_scheme(raw) {
        return blocked_image_source();
    }

    match resolve_local_image_path(raw, base_dir) {
        Some(valid) => ImageSource::from(valid),
        None => blocked_image_source(),
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{ImageSource, Resource, SharedUri};

    use super::{BLOCKED_IMAGE_URI, resolve_markdown_image_source, sanitize_external_url};

    #[::core::prelude::rust_2024::test]
    fn resolves_relative_image_paths_against_document_dir() {
        let temp_root =
            std::env::temp_dir().join(format!("mdpane-img-rel-test-{}", std::process::id()));
        let assets_dir = temp_root.join("assets");
        std::fs::create_dir_all(&assets_dir).unwrap();
        let file = assets_dir.join("banner.png");
        std::fs::write(&file, b"png").unwrap();
        let expected = std::fs::canonicalize(&file).unwrap();

        let uri: SharedUri = "assets/banner.png".into();
        match resolve_markdown_image_source(&uri, Some(&temp_root)) {
            ImageSource::Resource(Resource::Path(path)) => {
                assert_eq!(path.as_ref(), expected.as_path());
            }
            _ => panic!("expected Resource::Path for relative image"),
        }

        let _ = std::fs::remove_dir_all(&temp_root);
    }

    #[::core::prelude::rust_2024::test]
    fn resolves_percent_encoded_and_fragment_local_images_when_present() {
        let temp_root =
            std::env::temp_dir().join(format!("mdpane-img-frag-test-{}", std::process::id()));
        std::fs::create_dir_all(&temp_root).unwrap();
        let file = temp_root.join("my banner.png");
        std::fs::write(&file, b"png").unwrap();
        let expected = std::fs::canonicalize(&file).unwrap();

        let uri: SharedUri = "my%20banner.png#gh-dark-mode-only".into();
        match resolve_markdown_image_source(&uri, Some(&temp_root)) {
            ImageSource::Resource(Resource::Path(path)) => {
                assert_eq!(path.as_ref(), expected.as_path());
            }
            _ => panic!("expected Resource::Path for existing local image"),
        }

        let _ = std::fs::remove_dir_all(&temp_root);
    }

    #[::core::prelude::rust_2024::test]
    fn blocks_external_unc_and_non_regular_image_sources() {
        for bad in [
            "https://example.com/logo.png",
            "http://example.com/logo.png",
            "data:image/png;base64,iVBORw0KGgo=",
            "//attacker.com/share/leak.png",
            "\\\\attacker.com\\share\\leak.png",
            "file://attacker.com/share/leak.png",
            "file:///dev/zero",
            "/dev/null",
            "missing.png",
        ] {
            let uri: SharedUri = bad.into();
            match resolve_markdown_image_source(&uri, None) {
                ImageSource::Resource(Resource::Uri(resolved)) => {
                    assert_eq!(resolved.as_ref(), BLOCKED_IMAGE_URI, "for input {bad}");
                }
                _ => panic!("expected blocked Resource::Uri for {bad}"),
            }
        }
    }

    #[::core::prelude::rust_2024::test]
    fn sanitizes_external_urls() {
        assert_eq!(
            sanitize_external_url("  https://example.com/a?b=1#c  "),
            Some("https://example.com/a?b=1#c")
        );
        assert_eq!(sanitize_external_url("javascript:alert(1)"), None);
        assert_eq!(sanitize_external_url("file:///etc/passwd"), None);
        assert_eq!(sanitize_external_url("https://"), None);
        assert_eq!(sanitize_external_url("https:///path"), None);
        assert_eq!(sanitize_external_url("https://example.com/a\nb"), None);
        assert_eq!(sanitize_external_url("https://example.com/a\0b"), None);
    }
}
