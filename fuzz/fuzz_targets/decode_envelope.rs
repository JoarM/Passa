//! Arbitrary bytes on the control stream: the frame decoder must never panic,
//! and every message it returns must re-encode to a frame that decodes to the
//! same message.

#![no_main]

use passa_protocol::framing::{FrameDecoder, encode_frame};
use passa_protocol::proto::Envelope;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let mut decoder = FrameDecoder::new();
    decoder.push(data);
    while let Ok(Some(message)) = decoder.next_frame::<Envelope>() {
        let frame = encode_frame(&message).expect("a decoded message is within the limit");
        let mut again = FrameDecoder::new();
        again.push(&frame);
        let decoded: Envelope = again.next_frame().unwrap().unwrap();
        assert_eq!(decoded, message);
    }
});
