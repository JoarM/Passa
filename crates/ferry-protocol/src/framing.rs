//! Length-prefixed message framing (protocol.md §5).
//!
//! Every control message (`Envelope`) and every file stream header
//! (`FileHeader`) is a 4-byte big-endian length followed by that many bytes of
//! encoded protobuf.

use prost::Message;

use crate::limits::MAX_MESSAGE_SIZE;

const LENGTH_PREFIX: usize = 4;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrameError {
    /// The length prefix (or a message being encoded) is over the limit.
    /// The connection must be closed with `PROTOCOL_ERROR` (§5.1).
    TooLarge { len: usize, max: usize },
    /// The bytes are not a valid encoding of the expected message.
    Decode(prost::DecodeError),
}

impl std::fmt::Display for FrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge { len, max } => {
                write!(f, "message of {len} bytes exceeds the {max}-byte limit")
            }
            Self::Decode(err) => write!(f, "invalid message encoding: {err}"),
        }
    }
}

impl std::error::Error for FrameError {}

/// Encodes `message` with its length prefix.
pub fn encode_frame<M: Message>(message: &M) -> Result<Vec<u8>, FrameError> {
    let len = message.encoded_len();
    if len > MAX_MESSAGE_SIZE {
        return Err(FrameError::TooLarge {
            len,
            max: MAX_MESSAGE_SIZE,
        });
    }
    let mut out = Vec::with_capacity(LENGTH_PREFIX + len);
    // `len` fits in u32 because MAX_MESSAGE_SIZE does.
    out.extend_from_slice(&(len as u32).to_be_bytes());
    message
        .encode(&mut out)
        .expect("Vec<u8> grows as needed, so encoding cannot run out of space");
    Ok(out)
}

/// Incremental decoder for a stream of length-prefixed messages.
///
/// Push bytes as they arrive with [`push`](Self::push), then call
/// [`next_frame`](Self::next_frame) until it returns `Ok(None)`.
#[derive(Debug, Clone)]
pub struct FrameDecoder {
    buf: Vec<u8>,
    max_size: usize,
}

impl Default for FrameDecoder {
    fn default() -> Self {
        Self::new()
    }
}

impl FrameDecoder {
    pub fn new() -> Self {
        Self::with_max_size(MAX_MESSAGE_SIZE)
    }

    /// A decoder with a smaller limit, e.g. for file stream headers.
    pub fn with_max_size(max_size: usize) -> Self {
        Self {
            buf: Vec::new(),
            max_size: max_size.min(MAX_MESSAGE_SIZE),
        }
    }

    pub fn push(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    /// Returns the next complete message, `Ok(None)` if more bytes are needed,
    /// or an error if the stream is invalid. An oversized length prefix is
    /// rejected as soon as it arrives, before the message body is buffered.
    pub fn next_frame<M: Message + Default>(&mut self) -> Result<Option<M>, FrameError> {
        let Some(prefix) = self.buf.first_chunk::<LENGTH_PREFIX>() else {
            return Ok(None);
        };
        let len = u32::from_be_bytes(*prefix) as usize;
        if len > self.max_size {
            return Err(FrameError::TooLarge {
                len,
                max: self.max_size,
            });
        }
        let end = LENGTH_PREFIX + len;
        if self.buf.len() < end {
            return Ok(None);
        }
        let message = M::decode(&self.buf[LENGTH_PREFIX..end]).map_err(FrameError::Decode)?;
        self.buf.drain(..end);
        Ok(Some(message))
    }

    /// Number of bytes buffered but not yet returned as a message.
    pub fn buffered(&self) -> usize {
        self.buf.len()
    }

    /// Returns the bytes after the last decoded message. On a file stream,
    /// these are the first bytes of file data that arrived together with the
    /// `FileHeader`.
    pub fn into_remaining(self) -> Vec<u8> {
        self.buf
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::{Envelope, FileHeader, Hello, TrustConfirm, envelope};

    fn hello(name: &str) -> Envelope {
        Envelope {
            message: Some(envelope::Message::Hello(Hello {
                device_name: name.into(),
                ..Default::default()
            })),
        }
    }

    #[test]
    fn prefix_is_big_endian_length() {
        let frame = encode_frame(&hello("A")).unwrap();
        let len = u32::from_be_bytes(frame[..4].try_into().unwrap()) as usize;
        assert_eq!(len, frame.len() - 4);
    }

    #[test]
    fn decodes_messages_split_across_pushes() {
        let mut bytes = encode_frame(&hello("first")).unwrap();
        bytes.extend(encode_frame(&hello("second")).unwrap());

        let mut decoder = FrameDecoder::new();
        let mut decoded = Vec::new();
        for byte in bytes {
            decoder.push(&[byte]);
            while let Some(message) = decoder.next_frame::<Envelope>().unwrap() {
                decoded.push(message);
            }
        }
        assert_eq!(decoded, vec![hello("first"), hello("second")]);
        assert_eq!(decoder.buffered(), 0);
    }

    #[test]
    fn empty_message_has_zero_length() {
        // TrustConfirm { matched: false } encodes to zero bytes.
        let frame = encode_frame(&TrustConfirm { matched: false }).unwrap();
        assert_eq!(frame, vec![0, 0, 0, 0]);
        let mut decoder = FrameDecoder::new();
        decoder.push(&frame);
        assert_eq!(
            decoder.next_frame::<TrustConfirm>().unwrap(),
            Some(TrustConfirm { matched: false })
        );
    }

    #[test]
    fn rejects_oversized_length_before_body_arrives() {
        let mut decoder = FrameDecoder::new();
        decoder.push(&((MAX_MESSAGE_SIZE as u32) + 1).to_be_bytes());
        assert!(matches!(
            decoder.next_frame::<Envelope>(),
            Err(FrameError::TooLarge { .. })
        ));
    }

    #[test]
    fn accepts_length_exactly_at_limit() {
        let mut decoder = FrameDecoder::with_max_size(8);
        decoder.push(&8u32.to_be_bytes());
        assert_eq!(decoder.next_frame::<Envelope>(), Ok(None));
    }

    #[test]
    fn rejects_invalid_encoding() {
        let mut decoder = FrameDecoder::new();
        // Length 1, then a field tag with wire type 7, which doesn't exist.
        decoder.push(&[0, 0, 0, 1, 0x0f]);
        assert!(matches!(
            decoder.next_frame::<Envelope>(),
            Err(FrameError::Decode(_))
        ));
    }

    #[test]
    fn keeps_file_data_after_header() {
        let header = FileHeader {
            transfer_id: vec![7; 16],
            entry_id: 3,
            offset: 0,
        };
        let mut bytes = encode_frame(&header).unwrap();
        bytes.extend_from_slice(b"file data");

        let mut decoder = FrameDecoder::new();
        decoder.push(&bytes);
        assert_eq!(decoder.next_frame::<FileHeader>().unwrap(), Some(header));
        assert_eq!(decoder.into_remaining(), b"file data");
    }
}
