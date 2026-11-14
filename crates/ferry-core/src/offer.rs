//! Building an offer from the items the user picked.

use std::collections::HashMap;
use std::path::PathBuf;

use ferry_protocol::limits::MAX_MESSAGE_SIZE;
use ferry_protocol::offer::validate_offer;
use ferry_protocol::path::validate_path;
use ferry_protocol::proto::{Entry, EntryKind, Envelope, Offer, envelope::Message};
use ferry_storage::{FileHandle, SourceKind, StorageProvider, walk_paths};
use ferry_transport::SendRequest;
use prost::Message as _;

use crate::api::{SendItem, TransferError, TransferId};

/// An offer ready to send.
#[derive(Debug)]
pub(crate) struct BuiltOffer {
    pub(crate) request: SendRequest,
    /// Offer path of each entry, for `FileFinished` events.
    pub(crate) paths: HashMap<u32, String>,
    /// Items that were left out, for the user.
    pub(crate) skipped: Vec<String>,
}

impl BuiltOffer {
    pub(crate) fn total_size(&self) -> u64 {
        self.request.offer.total_size
    }

    pub(crate) fn file_count(&self) -> u64 {
        u64::from(self.request.offer.total_count)
    }
}

/// Walks folders, opens platform sources and builds the offer. Blocking:
/// run it on a blocking thread.
pub(crate) fn build_offer(
    transfer_id: TransferId,
    items: &[SendItem],
    storage: &dyn StorageProvider,
) -> Result<BuiltOffer, TransferError> {
    build_offer_with_limit(transfer_id, items, storage, MAX_MESSAGE_SIZE)
}

fn build_offer_with_limit(
    transfer_id: TransferId,
    items: &[SendItem],
    storage: &dyn StorageProvider,
    max_size: usize,
) -> Result<BuiltOffer, TransferError> {
    let mut entries = Vec::new();
    let mut sources = HashMap::new();
    let mut skipped = Vec::new();

    let paths: Vec<PathBuf> = items
        .iter()
        .filter_map(|item| match item {
            SendItem::Path { path } => Some(path.clone()),
            SendItem::Handle { .. } => None,
        })
        .collect();
    let walk = walk_paths(&paths);
    for item in walk.entries {
        let entry_id = entries.len() as u32 + 1;
        let kind = match item.kind {
            SourceKind::File => {
                sources.insert(entry_id, FileHandle::Path(item.source));
                EntryKind::File
            }
            SourceKind::Directory => EntryKind::Directory,
        };
        entries.push(Entry {
            entry_id,
            path: item.relative_path,
            kind: kind as i32,
            size: item.size,
            modified_unix_ms: item.modified_unix_ms,
        });
    }
    skipped.extend(walk.skipped.iter().map(|s| s.path.display().to_string()));

    for item in items {
        let SendItem::Handle {
            source_id,
            relative_path,
            size,
            modified_unix_ms,
        } = item
        else {
            continue;
        };
        if validate_path(relative_path).is_err() {
            skipped.push(relative_path.clone());
            continue;
        }
        // Opened now, so a source that's gone is reported before sending.
        match storage.open_source(source_id) {
            Ok(handle) => {
                let entry_id = entries.len() as u32 + 1;
                sources.insert(entry_id, handle);
                entries.push(Entry {
                    entry_id,
                    path: relative_path.clone(),
                    kind: EntryKind::File as i32,
                    size: *size,
                    modified_unix_ms: *modified_unix_ms,
                });
            }
            Err(_) => skipped.push(relative_path.clone()),
        }
    }

    if entries.is_empty() {
        return Err(TransferError::NothingToSend);
    }
    let offer = Offer {
        transfer_id: transfer_id.to_vec(),
        total_size: entries.iter().map(|e| e.size).sum(),
        total_count: entries.len() as u32,
        entries,
    };
    check_size(&offer, max_size)?;
    // The same checks the receiver makes, e.g. two platform items with the
    // same path.
    validate_offer(offer.clone()).map_err(|e| TransferError::Storage(e.to_string()))?;

    let paths = offer
        .entries
        .iter()
        .map(|e| (e.entry_id, e.path.clone()))
        .collect();
    Ok(BuiltOffer {
        request: SendRequest { offer, sources },
        paths,
        skipped,
    })
}

/// The offer must fit in one control message (protocol.md §5.1).
fn check_size(offer: &Offer, max_size: usize) -> Result<(), TransferError> {
    let envelope = Envelope {
        message: Some(Message::Offer(offer.clone())),
    };
    if envelope.encoded_len() > max_size {
        return Err(TransferError::OfferTooLarge);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferry_storage::FsStorage;
    use std::fs;

    const ID: TransferId = [9; 16];

    fn storage() -> FsStorage {
        FsStorage::new(std::env::temp_dir().join("unused"))
    }

    #[test]
    fn paths_and_handles() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Trip");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("a.jpg"), b"aaa").unwrap();
        let single = dir.path().join("note.txt");
        fs::write(&single, b"hi").unwrap();
        // FsStorage treats the source ID as a path.
        let handle_source = dir.path().join("from-platform.bin");
        fs::write(&handle_source, b"12345").unwrap();

        let items = vec![
            SendItem::Path { path: folder },
            SendItem::Handle {
                source_id: handle_source.to_string_lossy().into_owned(),
                relative_path: "Shared/from-platform.bin".into(),
                size: 5,
                modified_unix_ms: None,
            },
            SendItem::Path { path: single },
            SendItem::Path {
                path: dir.path().join("missing"),
            },
            SendItem::Handle {
                source_id: "nope".into(),
                relative_path: "gone.bin".into(),
                size: 1,
                modified_unix_ms: None,
            },
            SendItem::Handle {
                source_id: "x".into(),
                relative_path: "../escape".into(),
                size: 1,
                modified_unix_ms: None,
            },
        ];
        let built = build_offer(ID, &items, &storage()).unwrap();
        let paths: Vec<&str> = built
            .request
            .offer
            .entries
            .iter()
            .map(|e| e.path.as_str())
            .collect();
        assert_eq!(
            paths,
            ["Trip", "Trip/a.jpg", "note.txt", "Shared/from-platform.bin"]
        );
        assert_eq!(built.total_size(), 3 + 2 + 5);
        assert_eq!(built.file_count(), 4);
        assert_eq!(built.request.sources.len(), 3);
        assert_eq!(built.skipped.len(), 3);
        assert_eq!(built.paths[&4], "Shared/from-platform.bin");
        assert_eq!(built.request.offer.transfer_id, ID.to_vec());
    }

    #[test]
    fn nothing_to_send() {
        let items = vec![SendItem::Path {
            path: PathBuf::from("/definitely/not/here"),
        }];
        assert_eq!(
            build_offer(ID, &items, &storage()).unwrap_err(),
            TransferError::NothingToSend
        );
        assert_eq!(
            build_offer(ID, &[], &storage()).unwrap_err(),
            TransferError::NothingToSend
        );
    }

    #[test]
    fn duplicate_platform_paths_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("f");
        fs::write(&source, b"x").unwrap();
        let item = SendItem::Handle {
            source_id: source.to_string_lossy().into_owned(),
            relative_path: "same.txt".into(),
            size: 1,
            modified_unix_ms: None,
        };
        assert!(matches!(
            build_offer(ID, &[item.clone(), item], &storage()),
            Err(TransferError::Storage(_))
        ));
    }

    #[test]
    fn offers_over_the_size_limit_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("many");
        fs::create_dir_all(&folder).unwrap();
        for i in 0..50 {
            fs::write(folder.join(format!("file-{i:03}.txt")), b"x").unwrap();
        }
        let items = vec![SendItem::Path { path: folder }];
        let small = build_offer_with_limit(ID, &items, &storage(), 1_000);
        assert_eq!(small.unwrap_err(), TransferError::OfferTooLarge);
        assert!(build_offer_with_limit(ID, &items, &storage(), 100_000).is_ok());
    }
}
