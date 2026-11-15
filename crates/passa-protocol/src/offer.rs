//! Offer validation (protocol.md §6.2 and §8.1).

use std::collections::{HashMap, HashSet};

use crate::path::{PathError, ancestors, comparison_key, validate_path};
use crate::proto::{Entry, EntryKind, Offer};

/// 16 random bytes identifying a transfer.
pub type TransferId = [u8; 16];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OfferError {
    /// `transfer_id` is not exactly 16 bytes.
    BadTransferId,
    NoEntries,
    DuplicateEntryId(u32),
    /// `kind` is unspecified or unknown.
    BadKind(u32),
    DirectoryWithSize(u32),
    InvalidPath {
        entry_id: u32,
        error: PathError,
    },
    /// Same path as an earlier entry, ignoring case.
    DuplicatePath(u32),
    /// The entry is inside a path that another entry declares as a file.
    ParentIsFile(u32),
    /// The sizes add up to more than `u64::MAX`.
    SizeOverflow,
    TotalSizeMismatch {
        declared: u64,
        actual: u64,
    },
    TotalCountMismatch {
        declared: u32,
        actual: usize,
    },
}

impl std::fmt::Display for OfferError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadTransferId => write!(f, "transfer ID is not 16 bytes"),
            Self::NoEntries => write!(f, "offer has no entries"),
            Self::DuplicateEntryId(id) => write!(f, "entry ID {id} is used more than once"),
            Self::BadKind(id) => write!(f, "entry {id} has an unknown kind"),
            Self::DirectoryWithSize(id) => write!(f, "directory entry {id} has a size"),
            Self::InvalidPath { entry_id, error } => {
                write!(f, "entry {entry_id} has an invalid path: {error}")
            }
            Self::DuplicatePath(id) => write!(f, "entry {id} duplicates another entry's path"),
            Self::ParentIsFile(id) => write!(f, "entry {id} is inside a path declared as a file"),
            Self::SizeOverflow => write!(f, "entry sizes overflow"),
            Self::TotalSizeMismatch { declared, actual } => {
                write!(f, "total size is {declared} but entries add up to {actual}")
            }
            Self::TotalCountMismatch { declared, actual } => {
                write!(
                    f,
                    "total count is {declared} but there are {actual} entries"
                )
            }
        }
    }
}

impl std::error::Error for OfferError {}

/// The kind of an entry in a validated offer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    File,
    Directory,
}

/// An offer that passed every check in protocol.md §6.2 and §8.1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedOffer {
    transfer_id: TransferId,
    entries: Vec<Entry>,
    index: HashMap<u32, usize>,
    total_size: u64,
}

impl ValidatedOffer {
    pub fn transfer_id(&self) -> &TransferId {
        &self.transfer_id
    }

    /// Entries in the order they appear in the offer.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn entry(&self, entry_id: u32) -> Option<&Entry> {
        self.index.get(&entry_id).map(|&i| &self.entries[i])
    }

    /// The entry's position in [`entries`](Self::entries).
    pub fn position(&self, entry_id: u32) -> Option<usize> {
        self.index.get(&entry_id).copied()
    }

    pub fn total_size(&self) -> u64 {
        self.total_size
    }

    /// Every entry, folders included: what `total_count` says on the wire.
    pub fn total_count(&self) -> usize {
        self.entries.len()
    }

    /// The files, without folders: what the user is told.
    pub fn file_count(&self) -> usize {
        self.entries
            .iter()
            .filter(|e| kind(e) == Kind::File)
            .count()
    }

    /// Converts back into the wire message.
    pub fn to_proto(&self) -> Offer {
        Offer {
            transfer_id: self.transfer_id.to_vec(),
            entries: self.entries.clone(),
            total_size: self.total_size,
            total_count: self.entries.len() as u32,
        }
    }
}

/// The kind of a validated entry.
pub fn kind(entry: &Entry) -> Kind {
    match EntryKind::try_from(entry.kind) {
        Ok(EntryKind::Directory) => Kind::Directory,
        _ => Kind::File,
    }
}

/// Whether an entry's bytes travel on a file stream. Directories and empty
/// files are created from the offer alone (§5.2).
pub fn has_data(entry: &Entry) -> bool {
    kind(entry) == Kind::File && entry.size > 0
}

/// Checks an offer against protocol.md §6.2 and §8.1.
pub fn validate_offer(offer: Offer) -> Result<ValidatedOffer, OfferError> {
    let transfer_id: TransferId = offer
        .transfer_id
        .as_slice()
        .try_into()
        .map_err(|_| OfferError::BadTransferId)?;

    if offer.entries.is_empty() {
        return Err(OfferError::NoEntries);
    }

    let mut index = HashMap::with_capacity(offer.entries.len());
    let mut paths = HashSet::with_capacity(offer.entries.len());
    let mut file_paths = HashSet::new();
    let mut total_size: u64 = 0;

    for (i, entry) in offer.entries.iter().enumerate() {
        let id = entry.entry_id;
        if index.insert(id, i).is_some() {
            return Err(OfferError::DuplicateEntryId(id));
        }
        match EntryKind::try_from(entry.kind) {
            Ok(EntryKind::File) => {}
            Ok(EntryKind::Directory) if entry.size != 0 => {
                return Err(OfferError::DirectoryWithSize(id));
            }
            Ok(EntryKind::Directory) => {}
            Ok(EntryKind::Unspecified) | Err(_) => return Err(OfferError::BadKind(id)),
        }
        validate_path(&entry.path).map_err(|error| OfferError::InvalidPath {
            entry_id: id,
            error,
        })?;

        let key = comparison_key(&entry.path);
        if kind(entry) == Kind::File {
            file_paths.insert(key.clone());
        }
        if !paths.insert(key) {
            return Err(OfferError::DuplicatePath(id));
        }
        total_size = total_size
            .checked_add(entry.size)
            .ok_or(OfferError::SizeOverflow)?;
    }

    // Checked after the loop so the order of entries doesn't matter.
    if !file_paths.is_empty() {
        for entry in &offer.entries {
            let key = comparison_key(&entry.path);
            if ancestors(&key).any(|parent| file_paths.contains(parent)) {
                return Err(OfferError::ParentIsFile(entry.entry_id));
            }
        }
    }

    if offer.total_size != total_size {
        return Err(OfferError::TotalSizeMismatch {
            declared: offer.total_size,
            actual: total_size,
        });
    }
    if offer.total_count as usize != offer.entries.len() {
        return Err(OfferError::TotalCountMismatch {
            declared: offer.total_count,
            actual: offer.entries.len(),
        });
    }

    Ok(ValidatedOffer {
        transfer_id,
        entries: offer.entries,
        index,
        total_size,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn file(entry_id: u32, path: &str, size: u64) -> Entry {
        Entry {
            entry_id,
            path: path.into(),
            kind: EntryKind::File as i32,
            size,
            modified_unix_ms: None,
        }
    }

    pub(crate) fn dir(entry_id: u32, path: &str) -> Entry {
        Entry {
            entry_id,
            path: path.into(),
            kind: EntryKind::Directory as i32,
            size: 0,
            modified_unix_ms: None,
        }
    }

    pub(crate) fn offer(entries: Vec<Entry>) -> Offer {
        Offer {
            transfer_id: vec![1; 16],
            total_size: entries.iter().map(|e| e.size).sum(),
            total_count: entries.len() as u32,
            entries,
        }
    }

    #[test]
    fn accepts_a_folder_with_files() {
        let validated = validate_offer(offer(vec![
            dir(1, "Photos"),
            file(2, "Photos/a.jpg", 100),
            file(3, "Photos/empty.txt", 0),
            dir(4, "Photos/Nested"),
            file(5, "Photos/Nested/b.jpg", 50),
        ]))
        .unwrap();
        assert_eq!(validated.total_size(), 150);
        assert_eq!(validated.total_count(), 5);
        assert_eq!(validated.file_count(), 3);
        assert_eq!(validated.entry(5).unwrap().path, "Photos/Nested/b.jpg");
        assert!(validated.entry(6).is_none());
        assert!(has_data(validated.entry(2).unwrap()));
        assert!(!has_data(validated.entry(3).unwrap()));
        assert!(!has_data(validated.entry(1).unwrap()));
    }

    #[test]
    fn round_trips_to_proto() {
        let original = offer(vec![file(1, "a", 1), file(2, "b", 2)]);
        let validated = validate_offer(original.clone()).unwrap();
        assert_eq!(validated.to_proto(), original);
    }

    #[test]
    fn rejects_bad_transfer_id() {
        let mut o = offer(vec![file(1, "a", 1)]);
        o.transfer_id = vec![1; 15];
        assert_eq!(validate_offer(o), Err(OfferError::BadTransferId));
    }

    #[test]
    fn rejects_empty_offer() {
        assert_eq!(validate_offer(offer(vec![])), Err(OfferError::NoEntries));
    }

    #[test]
    fn rejects_duplicate_entry_ids() {
        let o = offer(vec![file(1, "a", 1), file(1, "b", 1)]);
        assert_eq!(validate_offer(o), Err(OfferError::DuplicateEntryId(1)));
    }

    #[test]
    fn rejects_bad_kinds() {
        let mut unspecified = file(1, "a", 1);
        unspecified.kind = EntryKind::Unspecified as i32;
        assert_eq!(
            validate_offer(offer(vec![unspecified])),
            Err(OfferError::BadKind(1))
        );

        let mut unknown = file(2, "a", 1);
        unknown.kind = 42;
        assert_eq!(
            validate_offer(offer(vec![unknown])),
            Err(OfferError::BadKind(2))
        );
    }

    #[test]
    fn rejects_directory_with_size() {
        let mut d = dir(1, "a");
        d.size = 10;
        assert_eq!(
            validate_offer(offer(vec![d])),
            Err(OfferError::DirectoryWithSize(1))
        );
    }

    #[test]
    fn rejects_invalid_paths() {
        let o = offer(vec![file(1, "ok", 1), file(2, "../escape", 1)]);
        assert_eq!(
            validate_offer(o),
            Err(OfferError::InvalidPath {
                entry_id: 2,
                error: PathError::DotComponent
            })
        );
    }

    #[test]
    fn rejects_paths_differing_only_by_case() {
        let o = offer(vec![file(1, "Report.PDF", 1), file(2, "report.pdf", 1)]);
        assert_eq!(validate_offer(o), Err(OfferError::DuplicatePath(2)));
    }

    #[test]
    fn rejects_entries_inside_a_file() {
        // Checked regardless of entry order.
        for entries in [
            vec![file(1, "a", 1), file(2, "A/b", 1)],
            vec![file(2, "a/b", 1), file(1, "a", 1)],
        ] {
            assert_eq!(
                validate_offer(offer(entries)),
                Err(OfferError::ParentIsFile(2))
            );
        }
    }

    #[test]
    fn rejects_wrong_totals() {
        let mut o = offer(vec![file(1, "a", 10)]);
        o.total_size = 11;
        assert_eq!(
            validate_offer(o),
            Err(OfferError::TotalSizeMismatch {
                declared: 11,
                actual: 10
            })
        );

        let mut o = offer(vec![file(1, "a", 10)]);
        o.total_count = 2;
        assert_eq!(
            validate_offer(o),
            Err(OfferError::TotalCountMismatch {
                declared: 2,
                actual: 1
            })
        );
    }

    #[test]
    fn rejects_size_overflow() {
        let o = Offer {
            transfer_id: vec![1; 16],
            entries: vec![file(1, "a", u64::MAX), file(2, "b", 1)],
            total_size: 0,
            total_count: 2,
        };
        assert_eq!(validate_offer(o), Err(OfferError::SizeOverflow));
    }
}
