//! Path rules for offer entries (protocol.md §8.1).
//!
//! These checks make sure an incoming path can never point outside the
//! receive folder. Platform-specific name fixes (§8.2) happen later, in the
//! storage layer; they don't make an offer invalid.

use unicode_normalization::is_nfc;

use crate::limits::{MAX_PATH_BYTES, MAX_PATH_COMPONENT_BYTES};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathError {
    Empty,
    /// Starts with `/`.
    Absolute,
    /// Starts with a drive letter such as `C:`.
    DriveLetter,
    /// Contains `\`. This also rejects UNC prefixes such as `\\server`.
    Backslash,
    /// Contains NUL or another control character.
    ControlCharacter,
    /// Has a `.` or `..` component.
    DotComponent,
    /// Has an empty component, e.g. `a//b` or a trailing `/`.
    EmptyComponent,
    ComponentTooLong,
    TooLong,
    NotNfc,
}

impl std::fmt::Display for PathError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Empty => "path is empty",
            Self::Absolute => "path is absolute",
            Self::DriveLetter => "path starts with a drive letter",
            Self::Backslash => "path contains a backslash",
            Self::ControlCharacter => "path contains a control character",
            Self::DotComponent => "path contains a '.' or '..' component",
            Self::EmptyComponent => "path contains an empty component",
            Self::ComponentTooLong => "a path component is longer than 255 bytes",
            Self::TooLong => "path is longer than 4096 bytes",
            Self::NotNfc => "path is not in Unicode NFC form",
        })
    }
}

impl std::error::Error for PathError {}

/// Checks one entry path against the rules in protocol.md §8.1.
pub fn validate_path(path: &str) -> Result<(), PathError> {
    if path.is_empty() {
        return Err(PathError::Empty);
    }
    if path.len() > MAX_PATH_BYTES {
        return Err(PathError::TooLong);
    }
    if path.contains('\\') {
        return Err(PathError::Backslash);
    }
    if path.starts_with('/') {
        return Err(PathError::Absolute);
    }
    if let [first, b':', ..] = path.as_bytes()
        && first.is_ascii_alphabetic()
    {
        return Err(PathError::DriveLetter);
    }
    if path.chars().any(char::is_control) {
        return Err(PathError::ControlCharacter);
    }
    if !is_nfc(path) {
        return Err(PathError::NotNfc);
    }
    for component in path.split('/') {
        match component {
            "" => return Err(PathError::EmptyComponent),
            "." | ".." => return Err(PathError::DotComponent),
            c if c.len() > MAX_PATH_COMPONENT_BYTES => return Err(PathError::ComponentTooLong),
            _ => {}
        }
    }
    Ok(())
}

/// The form used to compare paths for duplicates, ignoring case (§8.1).
/// Only meaningful for paths that passed [`validate_path`].
pub fn comparison_key(path: &str) -> String {
    path.to_lowercase()
}

/// Every ancestor of a valid path, shortest first: `a/b/c` gives `a`, `a/b`.
pub fn ancestors(path: &str) -> impl Iterator<Item = &str> {
    path.match_indices('/').map(move |(i, _)| &path[..i])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_normal_paths() {
        for path in [
            "photo.jpg",
            "Holiday 2026/day 1/IMG_0001.HEIC",
            "notes: draft.txt", // ':' is fixed by the platform later (§8.2)
            "...hidden",
            "a.",
            "日本語/ファイル.txt",
            "CON", // reserved on Windows, but renamed later (§8.2)
        ] {
            assert_eq!(validate_path(path), Ok(()), "{path:?}");
        }
    }

    #[test]
    fn rejects_invalid_paths() {
        let cases = [
            ("", PathError::Empty),
            ("/etc/passwd", PathError::Absolute),
            ("C:/Windows", PathError::DriveLetter),
            ("c:file", PathError::DriveLetter),
            ("a\\b", PathError::Backslash),
            ("\\\\server\\share", PathError::Backslash),
            ("..", PathError::DotComponent),
            ("../outside", PathError::DotComponent),
            ("a/../../outside", PathError::DotComponent),
            ("./a", PathError::DotComponent),
            ("a//b", PathError::EmptyComponent),
            ("folder/", PathError::EmptyComponent),
            ("nul\0byte", PathError::ControlCharacter),
            ("new\nline", PathError::ControlCharacter),
            ("del\u{7f}", PathError::ControlCharacter),
            ("c1\u{85}control", PathError::ControlCharacter),
            // "é" as 'e' + combining acute accent is NFD, not NFC.
            ("cafe\u{301}.txt", PathError::NotNfc),
        ];
        for (path, expected) in cases {
            assert_eq!(validate_path(path), Err(expected), "{path:?}");
        }
    }

    #[test]
    fn enforces_length_limits() {
        let component = "a".repeat(MAX_PATH_COMPONENT_BYTES);
        assert_eq!(validate_path(&component), Ok(()));
        assert_eq!(
            validate_path(&format!("{component}a")),
            Err(PathError::ComponentTooLong)
        );

        // 16 components of 255 bytes plus 15 separators = 4095 bytes.
        let long = vec![component.as_str(); 16].join("/");
        assert_eq!(long.len(), 4_095);
        assert_eq!(validate_path(&long), Ok(()));
        assert_eq!(
            validate_path(&format!("{long}/ab")),
            Err(PathError::TooLong)
        );
    }

    #[test]
    fn component_limit_counts_bytes_not_characters() {
        // 'ä' is 2 bytes in UTF-8, so 128 of them are 256 bytes.
        assert_eq!(
            validate_path(&"ä".repeat(128)),
            Err(PathError::ComponentTooLong)
        );
    }

    #[test]
    fn lists_ancestors() {
        assert_eq!(ancestors("a/b/c").collect::<Vec<_>>(), ["a", "a/b"]);
        assert_eq!(ancestors("file").count(), 0);
    }

    #[test]
    fn comparison_ignores_case() {
        assert_eq!(
            comparison_key("Photos/IMG.JPG"),
            comparison_key("photos/img.jpg")
        );
        assert_eq!(comparison_key("ÄÖ"), comparison_key("äö"));
    }
}
