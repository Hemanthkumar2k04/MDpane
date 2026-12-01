use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf, Prefix};

pub(crate) fn percent_decode_utf8(raw: &str) -> Option<String> {
    if raw.contains('\0') {
        return None;
    }
    let mut decoded = Vec::with_capacity(raw.len());
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(byte) = u8::from_str_radix(hex, 16)
        {
            if byte == 0 {
                return None;
            }
            decoded.push(byte);
            i += 3;
            continue;
        }
        decoded.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(decoded).ok()
}

pub(crate) fn has_non_drive_uri_scheme(raw: &str) -> bool {
    let Some((scheme, _)) = raw.split_once(':') else {
        return false;
    };
    scheme.len() >= 2
        && scheme.as_bytes()[0].is_ascii_alphabetic()
        && scheme
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
}

pub(crate) fn is_unc_or_device_raw(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    bytes.len() >= 2 && matches!(bytes[0], b'/' | b'\\') && matches!(bytes[1], b'/' | b'\\')
}

pub(crate) fn is_unc_or_device_path(path: &Path) -> bool {
    if path.to_string_lossy().contains('\0') {
        return true;
    }
    matches!(
        path.components().next(),
        Some(Component::Prefix(prefix))
            if matches!(
                prefix.kind(),
                Prefix::UNC(_, _) | Prefix::VerbatimUNC(_, _) | Prefix::DeviceNS(_)
            )
    )
}

pub(crate) fn parse_file_uri(text: &str) -> Option<PathBuf> {
    let text = text.trim();
    if text.contains('\0') {
        return None;
    }
    let prefix = text.get(..7)?;
    if !prefix.eq_ignore_ascii_case("file://") {
        return None;
    }
    let rest = &text[7..];
    // Per RFC 8089, only accept an empty host (`file:///...`) or `localhost` (`file://localhost/...`).
    let path_part = if rest.starts_with('/') {
        rest
    } else if rest
        .get(..9)
        .is_some_and(|host| host.eq_ignore_ascii_case("localhost"))
        && rest.as_bytes().get(9) == Some(&b'/')
    {
        &rest[9..]
    } else {
        return None;
    };

    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut decoded = percent_decode_utf8(path_part)?;
    if decoded.contains('\0') {
        return None;
    }

    #[cfg(windows)]
    if decoded.starts_with('/') && decoded.as_bytes().get(2) == Some(&b':') {
        decoded.remove(0);
    }

    if is_unc_or_device_raw(&decoded) {
        return None;
    }

    let path = PathBuf::from(decoded);
    if is_unc_or_device_path(&path) {
        return None;
    }
    Some(path)
}

pub(crate) fn parse_open_target(raw: &OsStr) -> Option<PathBuf> {
    let text = raw.to_string_lossy();
    if text.contains('\0') {
        return None;
    }

    let path = if text
        .get(..7)
        .is_some_and(|p| p.eq_ignore_ascii_case("file://"))
    {
        parse_file_uri(&text)?
    } else if has_non_drive_uri_scheme(text.trim()) || is_unc_or_device_raw(text.trim()) {
        return None;
    } else {
        PathBuf::from(raw)
    };

    if is_unc_or_device_path(&path) {
        return None;
    }
    std::path::absolute(path).ok()
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::path::Path;

    use super::{parse_file_uri, parse_open_target, percent_decode_utf8};

    #[::core::prelude::rust_2024::test]
    fn rejects_nul_bytes_in_percent_decoding_and_targets() {
        assert_eq!(percent_decode_utf8("foo%00bar.md"), None);
        assert_eq!(parse_file_uri("file:///tmp/foo%00bar.md"), None);
        assert_eq!(parse_open_target(OsStr::new("foo\0bar.md")), None);
    }

    #[::core::prelude::rust_2024::test]
    fn rejects_remote_file_uri_hosts_and_unc_paths() {
        assert_eq!(parse_file_uri("file://attacker.com/share/doc.md"), None);
        assert_eq!(parse_file_uri("file:////attacker.com/share/doc.md"), None);
        assert_eq!(
            parse_file_uri("file://localhost//attacker.com/share/doc.md"),
            None
        );
        assert_eq!(
            parse_open_target(OsStr::new("//attacker.com/share/doc.md")),
            None
        );
        assert_eq!(
            parse_open_target(OsStr::new("\\\\attacker.com\\share\\doc.md")),
            None
        );
        assert_eq!(
            parse_open_target(OsStr::new("https://evil.com/doc.md")),
            None
        );
    }

    #[::core::prelude::rust_2024::test]
    fn accepts_local_file_uris() {
        assert_eq!(
            parse_file_uri("file:///tmp/hello%20world.md").as_deref(),
            Some(Path::new("/tmp/hello world.md"))
        );
        assert_eq!(
            parse_file_uri("file://localhost/tmp/hello.md").as_deref(),
            Some(Path::new("/tmp/hello.md"))
        );
    }
}
