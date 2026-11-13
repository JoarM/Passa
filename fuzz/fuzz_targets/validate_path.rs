//! Arbitrary entry paths: validation must never panic, and any path it
//! accepts must stay inside the receive folder on this OS (protocol.md §8.1).

#![no_main]

use std::path::{Component, Path};

use ferry_protocol::path::validate_path;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(path) = std::str::from_utf8(data) else {
        return;
    };
    if validate_path(path).is_ok() {
        for component in Path::new(path).components() {
            assert!(
                matches!(component, Component::Normal(_)),
                "{path:?} passed validation but has component {component:?}"
            );
        }
    }
});
