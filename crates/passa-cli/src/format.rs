//! Text formatting for the terminal.

use passa_core::{
    DeclineReason, Device, DeviceType, FileFailure, OfferStatus, TransferError, TransferOutcome,
    TrustState,
};

/// `1.5 MB`, `320 KB`, `12 B`. Decimal units, like file managers on macOS.
pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else if value < 10.0 {
        format!("{value:.1} {}", UNITS[unit])
    } else {
        format!("{value:.0} {}", UNITS[unit])
    }
}

/// "1 file", "3 files". Folders aren't counted, only the files in them.
pub fn files(count: impl Into<u64>) -> String {
    match count.into() {
        1 => "1 file".to_owned(),
        n => format!("{n} files"),
    }
}

pub fn device_type(device_type: DeviceType) -> &'static str {
    match device_type {
        DeviceType::Desktop => "desktop",
        DeviceType::Laptop => "laptop",
        DeviceType::Phone => "phone",
        DeviceType::Tablet => "tablet",
        DeviceType::Unspecified => "-",
    }
}

pub fn trust(state: TrustState) -> &'static str {
    match state {
        TrustState::Unknown => "-",
        TrustState::Trusted => "trusted",
        TrustState::Blocked => "blocked",
    }
}

/// One line per device: name, short ID, type, trust and addresses.
pub fn device_line(device: &Device) -> String {
    let addresses: Vec<String> = device.addresses.iter().map(ToString::to_string).collect();
    format!(
        "{:<24} {}  {:<8} {:<8} {}",
        device.name,
        device.id.short(),
        device_type(device.device_type),
        trust(device.trust),
        addresses.join(", ")
    )
}

pub fn progress(done: u64, total: u64, bytes_per_sec: u64) -> String {
    let percent = done
        .saturating_mul(100)
        .checked_div(total)
        .map_or(100, |p| p.min(100));
    format!(
        "{percent:>3}%  {} of {}  {}/s",
        size(done),
        size(total),
        size(bytes_per_sec)
    )
}

pub fn file_failure(failure: FileFailure) -> &'static str {
    match failure {
        FileFailure::HashMismatch => "the data was corrupted on the way",
        FileFailure::SizeMismatch => "the size didn't match",
        FileFailure::WriteFailed => "couldn't be written",
        FileFailure::SourceChanged => "changed while it was being sent",
        FileFailure::ReadFailed => "couldn't be read",
        FileFailure::Unknown(_) => "failed",
    }
}

pub fn decline_reason(reason: DeclineReason) -> &'static str {
    match reason {
        DeclineReason::User => "declined",
        DeclineReason::Timeout => "no answer in time",
        DeclineReason::Blocked => "declined",
        DeclineReason::RateLimited => "too many offers; try again in a minute",
        DeclineReason::Unspecified => "declined",
    }
}

pub fn outcome(outcome: &TransferOutcome) -> String {
    match outcome {
        TransferOutcome::Completed {
            succeeded,
            failed: 0,
        } => format!("Completed: {}", files(*succeeded)),
        TransferOutcome::Completed { succeeded, failed } => {
            format!(
                "Completed with errors: {}, {failed} failed",
                files(*succeeded)
            )
        }
        TransferOutcome::Declined { status, reason } => match status {
            OfferStatus::Busy => format!("Busy: {}", decline_reason(*reason)),
            OfferStatus::InsufficientSpace => "Not enough space on the receiver".into(),
            _ => format!("Declined: {}", decline_reason(*reason)),
        },
        TransferOutcome::Cancelled { by_peer: true } => "Cancelled by the other device".into(),
        TransferOutcome::Cancelled { by_peer: false } => "Cancelled".into(),
        TransferOutcome::Failed(error) => format!("Failed: {}", error_text(error)),
    }
}

fn error_text(error: &TransferError) -> String {
    error.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(size(0), "0 B");
        assert_eq!(size(999), "999 B");
        assert_eq!(size(1_500), "1.5 KB");
        assert_eq!(size(320_000), "320 KB");
        assert_eq!(size(4_700_000_000), "4.7 GB");
        assert_eq!(size(u64::MAX), "18446744 TB");
    }

    #[test]
    fn progress_lines() {
        assert_eq!(progress(0, 0, 0), "100%  0 B of 0 B  0 B/s");
        assert_eq!(
            progress(500_000, 1_000_000, 250_000),
            " 50%  500 KB of 1.0 MB  250 KB/s"
        );
    }

    #[test]
    fn outcomes() {
        assert_eq!(
            outcome(&TransferOutcome::Completed {
                succeeded: 3,
                failed: 0
            }),
            "Completed: 3 files"
        );
        assert_eq!(
            outcome(&TransferOutcome::Declined {
                status: OfferStatus::Busy,
                reason: DeclineReason::RateLimited
            }),
            "Busy: too many offers; try again in a minute"
        );
        assert!(outcome(&TransferOutcome::Failed(TransferError::Unreachable)).contains("firewall"));
    }
}
