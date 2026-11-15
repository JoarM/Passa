import Foundation
import PassaCore

/// How a transfer card looks: its icon and color family.
public enum Severity: Equatable {
    case inProgress
    case done
    case neutral
    case needsALook
    case failed
}

/// The one follow-up action a card can offer.
public enum FollowUp: Equatable {
    case none
    case showInFinder
    case tryAgain
    /// Passa may not be allowed on the local network: show how to allow it.
    case networkHelp
}

/// What a transfer card says.
public struct TransferText: Equatable {
    public var title: String
    public var detail: String
    public var severity: Severity
    public var followUp: FollowUp

    public init(_ title: String, _ detail: String, _ severity: Severity, _ followUp: FollowUp = .none) {
        self.title = title
        self.detail = detail
        self.severity = severity
        self.followUp = followUp
    }
}

/// What happened to the files of a transfer, for its final card.
public struct TransferFacts {
    public var direction: Direction
    public var deviceName: String
    public var fileCount: UInt64
    public var totalSize: UInt64
    public var elapsed: TimeInterval
    public var failedFiles: [(path: String, failure: FileFailure)]
    public var receiveFolder: String?

    public init(direction: Direction, deviceName: String, fileCount: UInt64, totalSize: UInt64, elapsed: TimeInterval,
                failedFiles: [(path: String, failure: FileFailure)], receiveFolder: String?) {
        self.direction = direction
        self.deviceName = deviceName
        self.fileCount = fileCount
        self.totalSize = totalSize
        self.elapsed = elapsed
        self.failedFiles = failedFiles
        self.receiveFolder = receiveFolder
    }
}

/// The words for every way a transfer ends, from the design canvas board
/// "Every way a transfer ends" (branddesign.md §11). The same as the Windows
/// app (Wording.cs), except where the platform differs: on Apple platforms
/// an unreachable device usually means Passa isn't allowed on the local
/// network, not a firewall.
public enum Wording {
    public static func inProgress(_ direction: Direction, _ deviceName: String, _ what: String) -> TransferText {
        TransferText(direction == .sending ? "Sending to \(deviceName)" : "Receiving from \(deviceName)", what, .inProgress)
    }

    public static func finished(_ facts: TransferFacts, _ outcome: TransferOutcome) -> TransferText {
        let device = facts.deviceName
        let sending = facts.direction == .sending
        switch outcome {
        case let .completed(succeeded, failed) where failed == 0:
            if sending {
                return TransferText("Sent \(Format.files(UInt64(succeeded))) to \(device)", sizeAndTime(facts), .done)
            }
            let detail = facts.receiveFolder.map { "Saved in \(Format.lastComponent($0))" } ?? sizeAndTime(facts)
            return TransferText("Received \(Format.files(UInt64(succeeded))) from \(device)", detail, .done, .showInFinder)

        case let .completed(succeeded, failed):
            let total = succeeded + failed
            let title = sending
                ? "Sent \(succeeded) of \(total) files to \(device)"
                : "Received \(succeeded) of \(total) files from \(device)"
            return TransferText(title, failedDetail(facts.failedFiles, Int(failed)), .needsALook, sending ? .tryAgain : .showInFinder)

        case let .declined(status, reason):
            if !sending {
                return reason == .timeout
                    ? TransferText("Files from \(device) weren't accepted in time", Format.files(facts.fileCount), .neutral)
                    : TransferText("You declined files from \(device)", Format.files(facts.fileCount), .neutral)
            }
            switch status {
            case .insufficientSpace:
                return TransferText("\(device) doesn't have enough space",
                                    "These files need \(Format.size(facts.totalSize)). Free up space on it, or send fewer files.", .needsALook)
            case .busy:
                return TransferText("\(device) is busy", "Try again in a moment.", .neutral, .tryAgain)
            case .invalidOffer:
                return TransferText("\(device) couldn't accept these files", "Try sending them again.", .failed, .tryAgain)
            default:
                if reason == .rateLimited {
                    return TransferText("\(device) is busy", "Try again in a moment.", .neutral, .tryAgain)
                }
                if reason == .timeout {
                    return TransferText("\(device) didn't answer", "Nobody accepted the files in time.", .neutral, .tryAgain)
                }
                return TransferText("\(device) declined", Format.files(facts.fileCount), .neutral)
            }

        case let .cancelled(byPeer):
            let title = byPeer
                ? "\(device) cancelled the transfer"
                : sending ? "You cancelled sending to \(device)" : "You cancelled receiving from \(device)"
            return TransferText(title, "", .neutral)

        case let .failed(error):
            return failedText(error, device)
        }
    }

    static func failedText(_ error: TransferError, _ device: String) -> TransferText {
        switch error {
        case .unreachable:
            return TransferText("Couldn't reach \(device)", "Passa may not be allowed to use the local network.", .failed, .networkHelp)
        case .identityMismatch:
            return TransferText("This isn't the device you expected",
                                "A different device answered as \(device). For your safety, nothing was sent.", .failed)
        case .connectionLost, .timedOut:
            return TransferText("The connection was lost",
                                "Make sure both devices are still on the same Wi-Fi, then try again.", .failed, .tryAgain)
        case .offerTooLarge:
            return TransferText("Too many files to send at once", "Send them in a few smaller groups.", .failed)
        case .nothingToSend:
            return TransferText("None of these files can be sent", "They may have been moved or deleted.", .failed)
        case .connectFailed:
            return TransferText("Couldn't connect to \(device)", "It may have turned off receiving.", .failed, .tryAgain)
        case .storage:
            return TransferText("Couldn't read the files", "They may have been moved, or be open in another app.", .failed, .tryAgain)
        case .invalidOffer:
            return TransferText("\(device) couldn't accept these files", "Try sending them again.", .failed, .tryAgain)
        default:
            return TransferText("Something went wrong with \(device)",
                                "Try again. If it keeps happening, update Passa on both devices.", .failed, .tryAgain)
        }
    }

    static func sizeAndTime(_ facts: TransferFacts) -> String {
        let seconds = max(1, Int(facts.elapsed.rounded()))
        let time = seconds < 60 ? "\(seconds) s" : "\((seconds + 30) / 60) min"
        return "\(Format.size(facts.totalSize)) in \(time)"
    }

    static func failedDetail(_ failed: [(path: String, failure: FileFailure)], _ count: Int) -> String {
        guard let first = failed.first else {
            return count == 1 ? "1 file failed." : "\(count) files failed."
        }
        // Offer paths always use "/".
        let name = first.path.split(separator: "/").last.map(String.init) ?? first.path
        let why: String
        switch first.failure {
        case .readFailed, .sourceChanged: why = "couldn't be read. It may have changed while sending."
        case .writeFailed: why = "couldn't be saved."
        case .hashMismatch, .sizeMismatch: why = "arrived damaged and was removed."
        default: why = "failed."
        }
        let more = count > 1 ? " \(count - 1) more failed too." : ""
        return "\(name) \(why)\(more)"
    }

    /// A command that failed straight away, in words for the user. (The
    /// bindings' own description is the Swift type name.)
    public static func message(_ error: Error) -> String {
        guard let error = error as? CoreError else {
            return error.localizedDescription
        }
        switch error {
        case let .InvalidArgument(detail): return "That didn't work: \(detail)."
        case .UnknownDevice: return "That device isn't nearby any more."
        case .UnknownTransfer: return "That transfer has already ended."
        case .NotConnected: return "Passa needs to be connected to that device first. Send it something, or scan its QR code."
        case .Stopped: return "Passa has stopped. Quit and open it again."
        case let .Identity(detail): return "Passa couldn't load this device's identity: \(detail)."
        case let .Storage(detail): return "Passa couldn't save its settings: \(detail)."
        case let .Network(detail): return "Network problem: \(detail)."
        }
    }
}
