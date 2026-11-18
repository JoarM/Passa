import Foundation
import PassaCore

/// Numbers and labels shown in the UI, the same on every platform
/// (platforms/windows/Passa.Windows/Format.cs).
public enum Format {
    /// "1.5 MB", "320 KB", "12 B". Decimal units, like passa-cli.
    public static func size(_ bytes: UInt64) -> String {
        let units = ["B", "KB", "MB", "GB", "TB"]
        var value = Double(bytes)
        var unit = 0
        while value >= 1000 && unit < units.count - 1 {
            value /= 1000
            unit += 1
        }
        if unit == 0 {
            return "\(bytes) B"
        }
        // String(format:) isn't localized: always a decimal point (English only for now).
        return value < 10
            ? String(format: "%.1f %@", value, units[unit])
            : String(format: "%.0f %@", value, units[unit])
    }

    /// "112.4 MB/s".
    public static func speed(_ bytesPerSecond: UInt64) -> String {
        let mb = Double(bytesPerSecond) / 1_000_000
        return mb >= 1
            ? String(format: "%.1f MB/s", mb)
            : String(format: "%.0f KB/s", Double(bytesPerSecond) / 1000)
    }

    /// How long a time left stays on screen before it changes, so it can be read.
    public static let timeLeftHold: TimeInterval = 5

    /// "8 s left", "About 25 s left" (in steps of 5 s), "About 3 min left",
    /// or empty when unknown.
    public static func timeLeft(done: UInt64, total: UInt64, bytesPerSecond: UInt64) -> String {
        if bytesPerSecond == 0 || done >= total {
            return ""
        }
        let seconds = (total - done) / bytesPerSecond
        if seconds < 10 {
            return "\(max(seconds, 1)) s left"
        }
        if seconds < 58 {
            return "About \((seconds + 2) / 5 * 5) s left"
        }
        return "About \((seconds + 30) / 60) min left"
    }

    /// "3 files", "1 file".
    public static func files(_ count: UInt64) -> String {
        count == 1 ? "1 file" : "\(count) files"
    }

    public static func deviceType(_ type: DeviceType) -> String {
        switch type {
        case .desktop: return "Desktop"
        case .laptop: return "Laptop"
        case .phone: return "Phone"
        case .tablet: return "Tablet"
        default: return "Device"
        }
    }

    /// The second line of a device: "Trusted · K7QX" or "Phone · PZ4D".
    public static func deviceSubtitle(_ type: DeviceType, _ trust: TrustState, _ shortFingerprint: String) -> String {
        trust == .trusted ? "Trusted · \(shortFingerprint)" : "\(deviceType(type)) · \(shortFingerprint)"
    }

    /// The top-level names in an offer: "Holiday.jpg, Beach.jpg and Notes.pdf",
    /// or "A, B, C and more" when there are more than three. (A folder is one
    /// name, however many files it holds.)
    public static func names(_ names: [String]) -> String {
        if names.isEmpty {
            return ""
        }
        if names.count > 3 {
            return names.prefix(3).joined(separator: ", ") + " and more"
        }
        return names.count == 1 ? names[0] : names.dropLast().joined(separator: ", ") + " and " + names[names.count - 1]
    }

    /// "482 913": two groups, easy to compare (branddesign.md §8).
    public static func verificationCode(_ code: String) -> String {
        code.count == 6 ? "\(code.prefix(3)) \(code.suffix(3))" : code
    }

    /// The last part of a path: "Passa" for "/Users/anna/Downloads/Passa/".
    public static func lastComponent(_ path: String) -> String {
        let trimmed = path.hasSuffix("/") ? String(path.dropLast()) : path
        return (trimmed as NSString).lastPathComponent
    }
}
