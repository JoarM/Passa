//! Arbitrary Offer messages: validation must never panic, and an accepted
//! offer must satisfy the rules it promises.

#![no_main]

use std::collections::HashSet;

use ferry_protocol::offer::validate_offer;
use ferry_protocol::path::validate_path;
use ferry_protocol::proto::Offer;
use libfuzzer_sys::fuzz_target;
use prost::Message;

fuzz_target!(|data: &[u8]| {
    let Ok(offer) = Offer::decode(data) else {
        return;
    };
    let Ok(validated) = validate_offer(offer) else {
        return;
    };
    let mut ids = HashSet::new();
    let mut total: u64 = 0;
    for entry in validated.entries() {
        assert!(ids.insert(entry.entry_id), "duplicate entry ID accepted");
        assert!(validate_path(&entry.path).is_ok(), "invalid path accepted");
        total += entry.size;
    }
    assert_eq!(total, validated.total_size());
});
