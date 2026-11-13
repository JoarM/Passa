//! Property tests for framing, path validation and offer validation.

use std::path::{Component, Path};

use ferry_protocol::framing::{FrameDecoder, encode_frame};
use ferry_protocol::offer::validate_offer;
use ferry_protocol::path::validate_path;
use ferry_protocol::proto::{
    Entry, EntryKind, Envelope, FileResult, Hello, Offer, TrustConfirm, envelope::Message,
};
use proptest::collection::vec;
use proptest::prelude::*;

fn arb_envelope() -> impl Strategy<Value = Envelope> {
    prop_oneof![
        (".{0,40}", any::<u32>(), vec("[a-z]{0,8}", 0..3)).prop_map(|(name, version, caps)| {
            Message::Hello(Hello {
                protocol_version: version,
                device_name: name,
                capabilities: caps,
                ..Default::default()
            })
        }),
        (any::<u32>(), any::<i32>())
            .prop_map(|(entry_id, error)| Message::FileResult(FileResult { entry_id, error })),
        any::<bool>().prop_map(|matched| Message::TrustConfirm(TrustConfirm { matched })),
    ]
    .prop_map(|message| Envelope {
        message: Some(message),
    })
}

/// Path components that may or may not be valid.
fn arb_component() -> impl Strategy<Value = String> {
    prop_oneof![
        4 => "[a-zA-Z0-9 _.-]{1,12}",
        1 => Just("..".to_string()),
        1 => Just(".".to_string()),
        1 => Just(String::new()),
        1 => "[a-zA-Z]:[a-z]{0,3}",
        1 => "[a-z]{0,3}[\\\\:<>|?*\u{0}\u{1f}\u{301}é日][a-z]{0,3}",
    ]
}

fn arb_path() -> impl Strategy<Value = String> {
    (any::<bool>(), vec(arb_component(), 1..6)).prop_map(|(leading_slash, parts)| {
        let joined = parts.join("/");
        if leading_slash {
            format!("/{joined}")
        } else {
            joined
        }
    })
}

/// A valid folder tree: unique directory and file names under a root.
fn arb_valid_offer() -> impl Strategy<Value = Offer> {
    (
        vec(any::<u8>(), 16),
        proptest::sample::subsequence((0..20).collect::<Vec<u32>>(), 1..20),
        vec(0u64..1_000_000, 20),
    )
        .prop_map(|(transfer_id, ids, sizes)| {
            let mut entries = vec![Entry {
                entry_id: 1_000,
                path: "Root".into(),
                kind: EntryKind::Directory as i32,
                size: 0,
                modified_unix_ms: None,
            }];
            for id in ids {
                let in_sub = id % 3 == 0;
                if in_sub && !entries.iter().any(|e| e.path == "Root/Sub") {
                    entries.push(Entry {
                        entry_id: 2_000,
                        path: "Root/Sub".into(),
                        kind: EntryKind::Directory as i32,
                        size: 0,
                        modified_unix_ms: None,
                    });
                }
                let folder = if in_sub { "Root/Sub" } else { "Root" };
                entries.push(Entry {
                    entry_id: id,
                    path: format!("{folder}/file {id}.bin"),
                    kind: EntryKind::File as i32,
                    size: sizes[id as usize],
                    modified_unix_ms: Some(1_700_000_000_000),
                });
            }
            Offer {
                transfer_id,
                total_size: entries.iter().map(|e| e.size).sum(),
                total_count: entries.len() as u32,
                entries,
            }
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn frames_round_trip_across_any_split(
        messages in vec(arb_envelope(), 1..8),
        chunk in 1usize..64,
    ) {
        let mut bytes = Vec::new();
        for message in &messages {
            bytes.extend(encode_frame(message).unwrap());
        }
        let mut decoder = FrameDecoder::new();
        let mut decoded = Vec::new();
        for piece in bytes.chunks(chunk) {
            decoder.push(piece);
            while let Some(message) = decoder.next_frame::<Envelope>().unwrap() {
                decoded.push(message);
            }
        }
        prop_assert_eq!(decoded, messages);
        prop_assert_eq!(decoder.buffered(), 0);
    }

    #[test]
    fn decoder_never_panics(bytes in vec(any::<u8>(), 0..256)) {
        let mut decoder = FrameDecoder::new();
        decoder.push(&bytes);
        while let Ok(Some(_)) = decoder.next_frame::<Envelope>() {}
    }

    #[test]
    fn valid_paths_stay_inside_the_receive_folder(path in arb_path()) {
        if validate_path(&path).is_ok() {
            // Parsed with this OS's rules: on Windows, prefixes such as "C:"
            // and "\\server" would show up as Prefix or RootDir components.
            let joined = Path::new("receive-folder").join(&path);
            prop_assert!(joined.starts_with("receive-folder"));
            for component in Path::new(&path).components() {
                prop_assert!(
                    matches!(component, Component::Normal(_)),
                    "{path:?} has component {component:?}"
                );
            }
        }
    }

    #[test]
    fn path_validation_never_panics(path in ".{0,64}") {
        let _ = validate_path(&path);
    }

    #[test]
    fn generated_folder_trees_are_valid(offer in arb_valid_offer()) {
        let count = offer.entries.len();
        let validated = validate_offer(offer).unwrap();
        prop_assert_eq!(validated.total_count(), count);
    }

    #[test]
    fn duplicate_ids_are_always_rejected(offer in arb_valid_offer(), pick in any::<prop::sample::Index>()) {
        let mut offer = offer;
        let i = pick.index(offer.entries.len());
        let duplicate = Entry { path: "Root/duplicate".into(), ..offer.entries[i].clone() };
        offer.total_size += duplicate.size;
        offer.total_count += 1;
        offer.entries.push(duplicate);
        prop_assert!(validate_offer(offer).is_err());
    }

    #[test]
    fn offer_validation_never_panics(
        transfer_id in vec(any::<u8>(), 0..20),
        entries in vec((any::<u32>(), arb_path(), -1i32..4, any::<u64>()), 0..8),
        total_size in any::<u64>(),
        total_count in any::<u32>(),
    ) {
        let offer = Offer {
            transfer_id,
            entries: entries
                .into_iter()
                .map(|(entry_id, path, kind, size)| Entry {
                    entry_id,
                    path,
                    kind,
                    size,
                    modified_unix_ms: None,
                })
                .collect(),
            total_size,
            total_count,
        };
        let _ = validate_offer(offer);
    }
}
