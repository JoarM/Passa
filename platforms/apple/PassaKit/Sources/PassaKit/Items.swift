import Foundation
import PassaCore

/// A device in the device list.
public struct DeviceItem: Identifiable, Equatable {
    public let id: String
    public var name: String
    public var type: DeviceType
    public var trust: TrustState
    public var shortFingerprint: String

    public init(_ device: Device) {
        id = device.id
        name = device.name
        type = device.deviceType
        trust = device.trust
        shortFingerprint = device.shortFingerprint
    }

    public var isTrusted: Bool { trust == .trusted }
    public var subtitle: String { Format.deviceSubtitle(type, trust, shortFingerprint) }
}

/// A trusted or blocked device in settings.
public struct TrustedItem: Identifiable, Equatable {
    public let id: String
    public var name: String
    public var trust: TrustState
    public var detail: String

    public var isBlocked: Bool { trust == .blocked }

    public init(_ device: TrustedDevice, now: Date = Date()) {
        id = device.id
        name = device.name
        trust = device.trust
        let since = TrustedItem.date(device.sinceUnixMs)
        detail = device.trust == .blocked
            ? "\(device.shortFingerprint) · blocked since \(since) · its offers are declined without asking you"
            : "\(device.shortFingerprint) · trusted since \(since)\(TrustedItem.lastSeen(device.lastSeenUnixMs, now: now))"
    }

    /// "14 Nov 2026". English only for now (branddesign.md §11), so not the system's month names.
    static func date(_ unixMs: Int64) -> String {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "d MMM yyyy"
        return formatter.string(from: Date(timeIntervalSince1970: Double(unixMs) / 1000))
    }

    static func lastSeen(_ unixMs: Int64?, now: Date) -> String {
        guard let unixMs else {
            return ""
        }
        let calendar = Calendar.current
        let seen = calendar.startOfDay(for: Date(timeIntervalSince1970: Double(unixMs) / 1000))
        let days = calendar.dateComponents([.day], from: seen, to: calendar.startOfDay(for: now)).day ?? 0
        switch days {
        case ...0: return " · seen today"
        case 1: return " · seen yesterday"
        default: return " · seen \(days) days ago"
        }
    }
}

/// A transfer card, live while the transfer runs.
public final class TransferItem: ObservableObject, Identifiable {
    public let id: String
    public let direction: Direction
    public let deviceName: String
    /// The other device, when known: the receiver, or the sender of an offer.
    public let deviceId: String?
    public let startedAt = Date()
    public var fileCount: UInt64 = 0
    public var totalSize: UInt64 = 0
    public var failedFiles: [(path: String, failure: FileFailure)] = []
    /// What was sent, so "Try Again" can send it again.
    public let sentPaths: [String]

    @Published public private(set) var title = ""
    @Published public private(set) var detail = ""
    @Published public private(set) var severity = Severity.inProgress
    @Published public private(set) var followUp = FollowUp.none
    /// 0 to 1, or nil before the first progress report.
    @Published public private(set) var fraction: Double?
    @Published public private(set) var progressText = ""
    @Published public private(set) var speedText = ""

    public init(id: String, direction: Direction, deviceName: String, deviceId: String?, what: String, sentPaths: [String] = []) {
        self.id = id
        self.direction = direction
        self.deviceName = deviceName
        self.deviceId = deviceId
        self.sentPaths = sentPaths
        apply(Wording.inProgress(direction, deviceName, what))
    }

    public var isActive: Bool { severity == .inProgress }

    private var timeLeft = ""
    private var timeLeftSince: TimeInterval = 0

    func progress(done: UInt64, total: UInt64, bytesPerSecond: UInt64, now: TimeInterval = ProcessInfo.processInfo.systemUptime) {
        fraction = total == 0 ? nil : min(1, Double(done) / Double(total))
        progressText = "\(Format.size(done)) of \(Format.size(total))"
        // The estimate moves with every report: change it only every few seconds.
        let estimate = Format.timeLeft(done: done, total: total, bytesPerSecond: bytesPerSecond)
        if estimate.isEmpty || timeLeft.isEmpty || now - timeLeftSince >= Format.timeLeftHold {
            timeLeft = estimate
            timeLeftSince = now
        }
        let left = timeLeft
        speedText = left.isEmpty ? Format.speed(bytesPerSecond) : "\(Format.speed(bytesPerSecond)) · \(left)"
    }

    func apply(_ text: TransferText) {
        title = text.title
        detail = text.detail
        severity = text.severity
        followUp = text.followUp
        if text.severity != .inProgress {
            fraction = nil
            speedText = ""
        }
    }
}

/// An offer waiting for the user's answer.
public struct OfferPrompt: Identifiable, Equatable {
    public let transferId: String
    public let senderId: String
    public let senderName: String
    public let shortFingerprint: String
    public let fileCount: UInt64
    public let totalSize: UInt64
    public let names: [String]
    /// Whether the sender is trusted already (then there's no "Trust…" button).
    public let senderTrusted: Bool

    public var id: String { transferId }
    public var title: String { "\(senderName) wants to send you \(Format.files(fileCount))" }
    public var detail: String { "\(Format.size(totalSize)) · Device code \(shortFingerprint)" }
    public var namesText: String { Format.names(names) }
}

/// A verification code to show (protocol.md §7.3).
public struct VerificationPrompt: Identifiable, Equatable {
    public let deviceId: String
    public let deviceName: String
    public let code: String
    public let requestedByPeer: Bool

    public var id: String { deviceId }
    public var groupedCode: String { Format.verificationCode(code) }
}
