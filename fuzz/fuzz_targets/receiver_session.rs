//! A malicious sender: arbitrary control-stream bytes fed to a receiver
//! session that has already exchanged Hello and accepted an offer. The
//! session must never panic, and must follow the action-ordering rules.
//!
//! Input layout: the first byte chooses how often the fuzzer's bytes are
//! interleaved with file stream events; the rest is the control stream.

#![no_main]

use std::time::{Duration, Instant};

use ferry_protocol::framing::FrameDecoder;
use ferry_protocol::proto::{
    DeviceType, Entry, EntryKind, Envelope, FileHeader, Hello, Offer, envelope::Message,
};
use ferry_protocol::session::{
    Action, Decision, LocalInfo, ReceiverSession, SessionConfig, SessionEvent,
};
use libfuzzer_sys::fuzz_target;

fn entry(entry_id: u32, path: &str, kind: EntryKind, size: u64) -> Entry {
    Entry {
        entry_id,
        path: path.into(),
        kind: kind as i32,
        size,
        modified_unix_ms: None,
    }
}

fn drain(session: &mut ReceiverSession, closed: &mut bool, finished: &mut bool) {
    while let Some(action) = session.poll_action() {
        let is_finished = matches!(action, Action::Event(SessionEvent::Finished(_)));
        let is_close = matches!(action, Action::Close(_));
        assert!(!(*closed && !is_finished), "{action:?} after Close");
        assert!(!(*finished && !is_close), "{action:?} after Finished");
        if is_close {
            assert!(!*closed, "second Close");
            *closed = true;
        }
        if is_finished {
            assert!(!*finished, "second Finished");
            *finished = true;
        }
    }
}

fuzz_target!(|data: &[u8]| {
    let Some((&mode, stream)) = data.split_first() else {
        return;
    };
    let mut now = Instant::now();
    let config = SessionConfig {
        local: LocalInfo {
            device_name: "Receiver".into(),
            device_type: DeviceType::Desktop,
            os: "linux".into(),
            app_version: "0".into(),
        },
        local_fingerprint: [1; 32],
        peer_fingerprint: [2; 32],
    };
    let (mut closed, mut finished) = (false, false);
    let mut session = ReceiverSession::new(config, now);

    let hello = Envelope {
        message: Some(Message::Hello(Hello::default())),
    };
    session.handle_message(hello, now);
    let entries = vec![
        entry(1, "d", EntryKind::Directory, 0),
        entry(2, "d/a", EntryKind::File, 4),
        entry(3, "b", EntryKind::File, 1),
    ];
    let offer = Offer {
        transfer_id: vec![7; 16],
        total_size: 5,
        total_count: entries.len() as u32,
        entries,
    };
    session.handle_message(
        Envelope {
            message: Some(Message::Offer(offer)),
        },
        now,
    );
    session.respond(Decision::Accept, now).unwrap();
    drain(&mut session, &mut closed, &mut finished);

    let mut decoder = FrameDecoder::new();
    for (i, chunk) in stream.chunks(16).enumerate() {
        decoder.push(chunk);
        loop {
            match decoder.next_frame::<Envelope>() {
                Ok(Some(envelope)) => session.handle_message(envelope, now),
                Ok(None) => break,
                Err(_) => return,
            }
            drain(&mut session, &mut closed, &mut finished);
        }
        // Interleave local events chosen by the mode byte.
        let entry_id = 1 + (i as u32 + u32::from(mode)) % 3;
        match (mode >> ((i % 4) * 2)) & 0b11 {
            0 => {
                let header = FileHeader {
                    transfer_id: vec![7; 16],
                    entry_id,
                    offset: 0,
                };
                let _ = session.file_stream_opened(&header, now);
            }
            1 => session.file_data_finished(entry_id, u64::from(chunk[0] % 6), [chunk[0]; 32], now),
            2 => session.entry_created(1, Ok(()), now),
            _ => {
                now += Duration::from_secs(u64::from(chunk[0]));
                session.handle_timeout(now);
            }
        }
        drain(&mut session, &mut closed, &mut finished);
        session.file_committed(entry_id, Ok(()), now);
        drain(&mut session, &mut closed, &mut finished);
    }
    assert_eq!(session.is_finished(), finished);
});
