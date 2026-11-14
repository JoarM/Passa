//! File name rules for writing received files (protocol.md §8.2–8.4).
//!
//! Offer paths are already validated (§8.1). These functions only adapt
//! valid names to what the local file system can store.

/// Longest file name written, in UTF-8 bytes. This is the Unix limit, and
/// it's also safe on Windows, which allows 255 UTF-16 units.
pub const MAX_NAME_BYTES: usize = 255;

/// How many ` (n)` names are tried before giving up.
pub const MAX_CONFLICT_NUMBER: u32 = 9_999;

/// Which file system name rules apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameRules {
    /// Windows: no `<>:"|?*`, no trailing dots or spaces, no reserved device
    /// names such as `CON` or `COM1`.
    Windows,
    /// macOS, Linux, Android and iOS: every valid offer name can be stored.
    Unix,
}

impl NameRules {
    /// The rules for the platform this is compiled for.
    pub const fn native() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else {
            Self::Unix
        }
    }
}

/// Characters Windows doesn't allow in names. `/`, `\` and control
/// characters are already rejected by path validation, but are listed so
/// the function is safe on any input.
const WINDOWS_INVALID: &[char] = &['<', '>', ':', '"', '|', '?', '*', '/', '\\'];

/// Reserved Windows device names. They are reserved with any extension too,
/// e.g. `CON.txt`.
const WINDOWS_RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$", "COM0", "COM1", "COM2", "COM3", "COM4",
    "COM5", "COM6", "COM7", "COM8", "COM9", "COM¹", "COM²", "COM³", "LPT0", "LPT1", "LPT2", "LPT3",
    "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9", "LPT¹", "LPT²", "LPT³",
];

/// Adapts one path component to the file system (protocol.md §8.2), and
/// shortens it to [`MAX_NAME_BYTES`] if a fix made it longer.
///
/// - Characters the file system can't store become `_`.
/// - Trailing dots and spaces, which Windows drops, become `_`.
/// - Reserved Windows names get `_` after the reserved part:
///   `CON.txt` → `CON_.txt`.
pub fn sanitize_component(name: &str, rules: NameRules) -> String {
    match rules {
        NameRules::Unix => fit_name(name, "", ""),
        NameRules::Windows => {
            // A fix can add a byte, and shortening can expose a new problem
            // (e.g. a stem cut down to `CON`), so shorten first and fix the
            // result, with less room each time until it fits.
            let mut max = MAX_NAME_BYTES;
            loop {
                let fixed = sanitize_windows(&fit_name_within(name, "", "", max));
                if fixed.len() <= MAX_NAME_BYTES || max == 0 {
                    return fixed;
                }
                max -= 1;
            }
        }
    }
}

fn sanitize_windows(name: &str) -> String {
    let mut fixed: String = name
        .chars()
        .map(|c| {
            if c.is_control() || WINDOWS_INVALID.contains(&c) {
                '_'
            } else {
                c
            }
        })
        .collect();

    let kept = fixed.trim_end_matches(['.', ' ']).len();
    let trailing = fixed.len() - kept;
    if trailing > 0 {
        fixed.truncate(kept);
        fixed.extend(std::iter::repeat_n('_', trailing));
    }

    // Windows ignores the extension and trailing spaces when it checks for
    // reserved names.
    let base_end = fixed.find('.').unwrap_or(fixed.len());
    let base = fixed[..base_end].trim_end_matches(' ');
    if WINDOWS_RESERVED
        .iter()
        .any(|reserved| reserved.eq_ignore_ascii_case(base))
    {
        fixed.insert(base.len(), '_');
    }
    fixed
}

/// Splits a name into stem and extension, the extension including its dot:
/// `photo.jpg` → (`photo`, `.jpg`), `archive.tar.gz` → (`archive.tar`,
/// `.gz`). Names starting with a dot, like `.bashrc`, have no extension.
pub fn split_extension(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(dot) if dot > 0 => name.split_at(dot),
        _ => (name, ""),
    }
}

/// The name to try for conflict number `n` (protocol.md §8.3): `n = 0` is
/// the name itself, then `photo (1).jpg`, `photo (2).jpg`, …
pub fn numbered_name(name: &str, n: u32) -> String {
    if n == 0 {
        fit_name(name, "", "")
    } else {
        fit_name(name, &format!(" ({n})"), "")
    }
}

/// Builds `stem + insert + extension + append` from `name`, shortening the
/// stem so the result is at most [`MAX_NAME_BYTES`]. If the extension is so
/// long that no stem fits, the whole name is shortened instead.
pub fn fit_name(name: &str, insert: &str, append: &str) -> String {
    fit_name_within(name, insert, append, MAX_NAME_BYTES)
}

fn fit_name_within(name: &str, insert: &str, append: &str, max: usize) -> String {
    let (stem, extension) = split_extension(name);
    let fixed = insert.len() + extension.len() + append.len();
    if stem.len() + fixed <= max {
        return format!("{stem}{insert}{extension}{append}");
    }
    if fixed < max {
        let stem = truncate_to(stem, max - fixed);
        return format!("{stem}{insert}{extension}{append}");
    }
    let tail = format!("{insert}{append}");
    let head = truncate_to(name, max.saturating_sub(tail.len()));
    truncate_to(&format!("{head}{tail}"), max).to_owned()
}

/// The longest prefix of `s` that is at most `max` bytes and ends on a
/// character boundary.
fn truncate_to(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Whether a transfer of `total_size` bytes fits in `free_space`, keeping
/// the 1% margin from protocol.md §8.4.
pub fn fits_in_free_space(total_size: u64, free_space: u64) -> bool {
    total_size
        .checked_add(total_size / 100)
        .is_some_and(|needed| needed <= free_space)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win(name: &str) -> String {
        sanitize_component(name, NameRules::Windows)
    }

    #[test]
    fn windows_invalid_characters() {
        assert_eq!(win("a<b>c:d\"e|f?g*h"), "a_b_c_d_e_f_g_h");
        assert_eq!(win("what?.txt"), "what_.txt");
        assert_eq!(win("tab\there"), "tab_here");
        assert_eq!(win("normal name.txt"), "normal name.txt");
        assert_eq!(win("ünïcödé 日本.txt"), "ünïcödé 日本.txt");
    }

    #[test]
    fn windows_trailing_dots_and_spaces() {
        assert_eq!(win("name."), "name_");
        assert_eq!(win("name. ."), "name___");
        assert_eq!(win("name "), "name_");
        assert_eq!(win("..."), "___");
        assert_eq!(win("a.b"), "a.b");
    }

    #[test]
    fn windows_reserved_names() {
        assert_eq!(win("CON"), "CON_");
        assert_eq!(win("con"), "con_");
        assert_eq!(win("Nul.txt"), "Nul_.txt");
        assert_eq!(win("com1.tar.gz"), "com1_.tar.gz");
        assert_eq!(win("LPT9"), "LPT9_");
        assert_eq!(win("COM¹"), "COM¹_");
        assert_eq!(win("CONIN$"), "CONIN$_");
        assert_eq!(win("CON .txt"), "CON_ .txt");
        // Only exact matches are reserved.
        assert_eq!(win("CONSOLE"), "CONSOLE");
        assert_eq!(win("COM10"), "COM10");
        assert_eq!(win("xCON"), "xCON");
        assert_eq!(win(".CON"), ".CON");
    }

    #[test]
    fn unix_keeps_names() {
        for name in ["a:b", "what?", "CON", "trailing.", "x*y"] {
            assert_eq!(sanitize_component(name, NameRules::Unix), name);
        }
    }

    #[test]
    fn sanitized_names_stay_short_enough() {
        // 255 bytes with a reserved base: adding `_` would make it 256.
        let name = format!("CON.{}", "x".repeat(251));
        assert_eq!(name.len(), 255);
        let fixed = win(&name);
        assert!(fixed.len() <= MAX_NAME_BYTES, "{}", fixed.len());
        assert!(!fixed.starts_with("CON."), "{fixed}");
        assert_eq!(win(&fixed), fixed, "fixing again changes nothing");

        // Shortening a long stem must not leave a reserved name behind.
        let name = format!("CONx.{}", "y".repeat(250));
        assert_eq!(name.len(), 255);
        assert_eq!(win(&name), name);
        let name = format!("CON?.{}", "y".repeat(250));
        let fixed = win(&name);
        assert!(fixed.len() <= MAX_NAME_BYTES);
        assert!(!fixed.starts_with("CON."), "{fixed}");
        assert_eq!(win(&fixed), fixed, "fixing again changes nothing");

        // A trailing space exposed by shortening is fixed too.
        let name = format!("{} {}", "a".repeat(254), "é");
        assert_eq!(name.len(), 257);
        let fixed = win(&name);
        assert!(fixed.len() <= MAX_NAME_BYTES);
        assert!(!fixed.ends_with(' '), "{fixed:?}");
    }

    #[test]
    fn extensions() {
        assert_eq!(split_extension("photo.jpg"), ("photo", ".jpg"));
        assert_eq!(split_extension("archive.tar.gz"), ("archive.tar", ".gz"));
        assert_eq!(split_extension(".bashrc"), (".bashrc", ""));
        assert_eq!(split_extension("README"), ("README", ""));
    }

    #[test]
    fn numbered_names() {
        assert_eq!(numbered_name("photo.jpg", 0), "photo.jpg");
        assert_eq!(numbered_name("photo.jpg", 1), "photo (1).jpg");
        assert_eq!(numbered_name("archive.tar.gz", 2), "archive.tar (2).gz");
        assert_eq!(numbered_name("Photos", 12), "Photos (12)");
        assert_eq!(numbered_name(".bashrc", 1), ".bashrc (1)");
    }

    #[test]
    fn numbered_long_names_keep_number_and_extension() {
        let name = format!("{}.jpg", "a".repeat(251));
        assert_eq!(name.len(), 255);
        let numbered = numbered_name(&name, 3);
        assert_eq!(numbered.len(), 255);
        assert!(numbered.ends_with("a (3).jpg"));
    }

    #[test]
    fn fitting_never_splits_characters() {
        // 'é' is 2 bytes, so 128 of them are 256 bytes.
        let name = "é".repeat(128);
        let fitted = fit_name(&name, " (1)", ".ferrypart");
        assert!(fitted.len() <= MAX_NAME_BYTES);
        assert!(fitted.ends_with(" (1).ferrypart"));
        assert!(fitted.starts_with('é'));
    }

    #[test]
    fn fitting_a_huge_extension() {
        let name = format!("a.{}", "x".repeat(253));
        let fitted = fit_name(&name, " (1)", ".ferrypart");
        assert!(fitted.len() <= MAX_NAME_BYTES);
        assert!(fitted.ends_with(" (1).ferrypart"));
    }

    #[test]
    fn free_space_margin() {
        assert!(fits_in_free_space(0, 0));
        assert!(fits_in_free_space(100, 101));
        assert!(!fits_in_free_space(100, 100));
        assert!(fits_in_free_space(1_000_000, 1_010_000));
        assert!(!fits_in_free_space(1_000_000, 1_009_999));
        assert!(!fits_in_free_space(u64::MAX, u64::MAX));
    }
}

#[cfg(test)]
mod properties {
    use super::*;
    use proptest::prelude::*;

    /// Names built from characters that are often special somewhere.
    fn names() -> impl Strategy<Value = String> {
        proptest::string::string_regex(r#"(CON|nul|COM1|LPT¹|a|é|日|\.| |<|\?|\*|:|"|\|){1,120}"#)
            .unwrap()
    }

    proptest! {
        #[test]
        fn windows_names_are_storable(name in names()) {
            let fixed = sanitize_component(&name, NameRules::Windows);
            prop_assert!(!fixed.is_empty());
            prop_assert!(fixed.len() <= MAX_NAME_BYTES);
            prop_assert!(!fixed.contains(WINDOWS_INVALID));
            prop_assert!(!fixed.ends_with(['.', ' ']));
            let base = fixed[..fixed.find('.').unwrap_or(fixed.len())].trim_end_matches(' ');
            prop_assert!(!WINDOWS_RESERVED.iter().any(|r| r.eq_ignore_ascii_case(base)));
            prop_assert_eq!(sanitize_component(&fixed, NameRules::Windows), fixed.clone());
        }

        #[test]
        fn numbered_names_fit(name in names(), n in 0..=MAX_CONFLICT_NUMBER) {
            let numbered = numbered_name(&name, n);
            prop_assert!(numbered.len() <= MAX_NAME_BYTES);
            if n > 0 {
                let marker = format!(" ({n})");
                prop_assert!(numbered.contains(&marker));
            }
        }
    }
}
