//! Error codes (protocol.md §9) and safe conversions of wire enum values.

use crate::proto;

/// QUIC application error codes used when closing a connection (§9.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CloseCode {
    Ok,
    ProtocolError,
    IdentityMismatch,
    Cancelled,
    Timeout,
    InternalError,
}

impl CloseCode {
    pub const fn to_wire(self) -> u64 {
        match self {
            Self::Ok => 0x00,
            Self::ProtocolError => 0x01,
            Self::IdentityMismatch => 0x02,
            Self::Cancelled => 0x03,
            Self::Timeout => 0x04,
            Self::InternalError => 0x05,
        }
    }

    /// Returns `None` for codes this version doesn't know.
    pub const fn from_wire(code: u64) -> Option<Self> {
        Some(match code {
            0x00 => Self::Ok,
            0x01 => Self::ProtocolError,
            0x02 => Self::IdentityMismatch,
            0x03 => Self::Cancelled,
            0x04 => Self::Timeout,
            0x05 => Self::InternalError,
            _ => return None,
        })
    }
}

/// QUIC stream reset codes for file streams (§9.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StreamCode {
    FileCancelled,
    SourceChanged,
    WriteFailed,
}

impl StreamCode {
    pub const fn to_wire(self) -> u64 {
        match self {
            Self::FileCancelled => 0x10,
            Self::SourceChanged => 0x11,
            Self::WriteFailed => 0x12,
        }
    }

    pub const fn from_wire(code: u64) -> Option<Self> {
        Some(match code {
            0x10 => Self::FileCancelled,
            0x11 => Self::SourceChanged,
            0x12 => Self::WriteFailed,
            _ => return None,
        })
    }
}

/// Why a single file failed. `FileError` on the wire, where 0 means success.
///
/// prost's generated getters map unknown enum values to the zero value, which
/// for `FileError` would silently mean "success". Always convert wire values
/// with [`FileFailure::from_wire`] instead, which treats unknown values as
/// failures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileFailure {
    HashMismatch,
    SizeMismatch,
    WriteFailed,
    SourceChanged,
    ReadFailed,
    /// A failure code from a newer protocol version.
    Unknown(i32),
}

impl FileFailure {
    /// `None` means success (`FILE_ERROR_UNSPECIFIED`).
    pub fn from_wire(value: i32) -> Option<Self> {
        use proto::FileError as E;
        match E::try_from(value) {
            Ok(E::Unspecified) => None,
            Ok(E::HashMismatch) => Some(Self::HashMismatch),
            Ok(E::SizeMismatch) => Some(Self::SizeMismatch),
            Ok(E::WriteFailed) => Some(Self::WriteFailed),
            Ok(E::SourceChanged) => Some(Self::SourceChanged),
            Ok(E::ReadFailed) => Some(Self::ReadFailed),
            Err(_) => Some(Self::Unknown(value)),
        }
    }

    pub fn to_wire(failure: Option<Self>) -> i32 {
        use proto::FileError as E;
        match failure {
            None => E::Unspecified as i32,
            Some(Self::HashMismatch) => E::HashMismatch as i32,
            Some(Self::SizeMismatch) => E::SizeMismatch as i32,
            Some(Self::WriteFailed) => E::WriteFailed as i32,
            Some(Self::SourceChanged) => E::SourceChanged as i32,
            Some(Self::ReadFailed) => E::ReadFailed as i32,
            Some(Self::Unknown(value)) => value,
        }
    }

    /// The stream reset code to use when this failure stops a file stream.
    pub const fn stream_code(self) -> StreamCode {
        match self {
            Self::SourceChanged => StreamCode::SourceChanged,
            Self::WriteFailed => StreamCode::WriteFailed,
            _ => StreamCode::FileCancelled,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_codes_round_trip() {
        for code in [
            CloseCode::Ok,
            CloseCode::ProtocolError,
            CloseCode::IdentityMismatch,
            CloseCode::Cancelled,
            CloseCode::Timeout,
            CloseCode::InternalError,
        ] {
            assert_eq!(CloseCode::from_wire(code.to_wire()), Some(code));
        }
        assert_eq!(CloseCode::from_wire(0x99), None);
    }

    #[test]
    fn stream_codes_round_trip() {
        for code in [
            StreamCode::FileCancelled,
            StreamCode::SourceChanged,
            StreamCode::WriteFailed,
        ] {
            assert_eq!(StreamCode::from_wire(code.to_wire()), Some(code));
        }
        assert_eq!(StreamCode::from_wire(0x00), None);
    }

    #[test]
    fn zero_file_error_is_success() {
        assert_eq!(FileFailure::from_wire(0), None);
    }

    #[test]
    fn unknown_file_error_is_a_failure_not_success() {
        assert_eq!(FileFailure::from_wire(99), Some(FileFailure::Unknown(99)));
        assert_eq!(FileFailure::to_wire(Some(FileFailure::Unknown(99))), 99);
    }

    #[test]
    fn file_failures_round_trip() {
        for failure in [
            FileFailure::HashMismatch,
            FileFailure::SizeMismatch,
            FileFailure::WriteFailed,
            FileFailure::SourceChanged,
            FileFailure::ReadFailed,
        ] {
            let wire = FileFailure::to_wire(Some(failure));
            assert_eq!(FileFailure::from_wire(wire), Some(failure));
        }
    }
}
