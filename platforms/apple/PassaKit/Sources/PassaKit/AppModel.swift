import Foundation
import PassaCore

/// What the app asks the user, one at a time.
public enum Prompt: Identifiable, Equatable {
    case offer(OfferPrompt)
    case verification(VerificationPrompt)

    public var id: String {
        switch self {
        case let .offer(offer): return "offer-" + offer.transferId
        case let .verification(code): return "verify-" + code.deviceId
        }
    }
}

/// The whole app's state, fed by the core's events (the Swift counterpart
/// of the Windows app's MainViewModel). Events arrive on the core's event
/// thread and are posted to the main thread before anything changes
/// (architecture.md §4.3), so use the model from the main thread only.
public final class AppModel: ObservableObject {
    private let core: PassaCore
    private let post: (@escaping () -> Void) -> Void
    private var transfersById: [String: TransferItem] = [:]
    private var knownNames: [String: String] = [:]
    /// Offers set aside while their sender's codes are compared ("Trust…").
    private var offersWaitingForTrust: [String: OfferPrompt] = [:]
    private var resolvedOffers: Set<String> = []

    @Published public private(set) var devices: [DeviceItem] = []
    /// Newest first.
    @Published public private(set) var transfers: [TransferItem] = []
    @Published public private(set) var trustedDevices: [TrustedItem] = []

    @Published public private(set) var thisDeviceName = ""
    @Published public private(set) var fingerprint = ""
    @Published public private(set) var shortFingerprint = ""
    @Published public private(set) var receiving = false
    @Published public private(set) var receiveFolder: String?
    @Published public private(set) var pairingUri: String?
    @Published public private(set) var port: UInt16?
    @Published public var lastError: String?
    /// Whether any transfer is running (the menu bar shows the "active" icon).
    @Published public private(set) var hasActiveTransfers = false

    /// Offers waiting for an answer, oldest first.
    @Published public private(set) var offers: [OfferPrompt] = []
    @Published public private(set) var verification: VerificationPrompt?

    /// A transfer finished, however it ended (for notifications).
    public var onTransferEnded: ((TransferItem) -> Void)?
    /// An offer arrived (for notifications when the window isn't in front).
    public var onOfferArrived: ((OfferPrompt) -> Void)?
    /// An offer was answered or ended elsewhere: remove its notification.
    public var onOfferClosed: ((String) -> Void)?

    /// - Parameter post: runs work on the main thread. Tests pass their own.
    public init(config: CoreConfig, secrets: SecretStore,
                post: @escaping (@escaping () -> Void) -> Void = { DispatchQueue.main.async(execute: $0) }) throws {
        let listener = Listener()
        self.post = post
        core = try PassaCore(config: config, listener: listener, secrets: secrets)
        listener.model = self
        refreshThisDevice()
        for device in core.devices() {
            upsert(device)
        }
        refreshTrusted()
    }

    deinit {
        core.stop()
    }

    // MARK: - What the screens show

    /// Verification first: it's usually what the person just asked for.
    public var currentPrompt: Prompt? {
        if let verification {
            return .verification(verification)
        }
        return offers.first.map(Prompt.offer)
    }

    public func deviceTransfers(_ deviceId: String) -> [TransferItem] {
        transfers.filter { $0.deviceId == deviceId }
    }

    public func nameOf(_ deviceId: String) -> String {
        devices.first { $0.id == deviceId }?.name ?? knownNames[deviceId] ?? "the other device"
    }

    public func isTrusted(_ deviceId: String) -> Bool {
        trustedDevices.contains { $0.id == deviceId && !$0.isBlocked }
    }

    // MARK: - Commands

    public func start() {
        core.start()
        refreshThisDevice()
    }

    public func stop() {
        core.stop()
    }

    /// Sends files and folders; returns false (with `lastError` set) if it couldn't start.
    @discardableResult
    public func send(to device: DeviceItem, paths: [String]) -> Bool {
        guard !paths.isEmpty else {
            return false
        }
        do {
            let id = try core.send(device: device.id, items: paths.map { SendItem.path(path: $0) })
            let what = paths.count == 1 ? Format.lastComponent(paths[0]) : "\(paths.count) items"
            add(TransferItem(id: id, direction: .sending, deviceName: device.name, deviceId: device.id, what: what, sentPaths: paths))
            return true
        } catch {
            lastError = Wording.message(error)
            return false
        }
    }

    /// "Try Again" on a finished card.
    public func retry(_ item: TransferItem) {
        if let id = item.deviceId, let device = devices.first(where: { $0.id == id }) {
            send(to: device, paths: item.sentPaths)
        } else {
            lastError = "\(item.deviceName) isn't nearby right now."
        }
    }

    public func respond(to offer: OfferPrompt, accept: Bool) {
        offers.removeAll { $0.transferId == offer.transferId }
        attempt { try core.respondToOffer(transferId: offer.transferId, accept: accept) }
    }

    /// "Trust…" on an offer: compare codes first; the offer comes back afterwards.
    public func trustFromOffer(_ offer: OfferPrompt) {
        offers.removeAll { $0.transferId == offer.transferId }
        offersWaitingForTrust[offer.senderId] = offer
        trust(offer.senderId)
    }

    /// Starts comparing verification codes with a device.
    public func trust(_ deviceId: String) {
        attempt { try core.trustDevice(device: deviceId) }
    }

    /// "Yes, it matches" or "No". A code the other device asked to compare is
    /// answered there, so closing it here only closes it.
    public func answerVerification(matched: Bool) {
        guard let prompt = verification else {
            return
        }
        verification = nil
        if !prompt.requestedByPeer {
            attempt { try core.confirmVerification(device: prompt.deviceId, matched: matched) }
        }
    }

    public func cancel(_ item: TransferItem) {
        attempt { try core.cancelTransfer(transferId: item.id) }
    }

    public func untrust(_ deviceId: String) {
        attempt { try core.untrustDevice(device: deviceId) }
    }

    public func block(_ deviceId: String) {
        attempt { try core.blockDevice(device: deviceId) }
    }

    public func connect(address: String) {
        let address = address.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !address.isEmpty else {
            return
        }
        attempt { try core.connectAddress(address: address) }
    }

    public func rename(_ name: String) {
        let name = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !name.isEmpty, name != thisDeviceName else {
            return
        }
        core.setDeviceName(name: name)
        // The core applies settings on its own thread, so reading them back
        // now could still give the old value.
        thisDeviceName = name
    }

    public func setReceiving(_ on: Bool) {
        core.setReceiving(enabled: on)
        receiving = on
    }

    public func setReceiveFolder(_ path: String) {
        core.setReceiveFolder(path: path)
        receiveFolder = path
    }

    /// Wi-Fi joined, address changed: rediscover.
    public func networkChanged() {
        core.networkChanged()
        refreshThisDevice()
    }

    /// Re-reads this device's name, receiving, folder, port and pairing link.
    public func refreshThisDevice() {
        let me = core.thisDevice()
        thisDeviceName = me.name
        fingerprint = me.fingerprint
        shortFingerprint = me.shortFingerprint
        receiving = me.receiving
        receiveFolder = me.receiveFolder
        port = me.port
        pairingUri = core.pairingUri()
    }

    // MARK: - Events

    func handle(_ event: Event) {
        switch event {
        case let .deviceFound(device), let .deviceUpdated(device):
            upsert(device)
        case let .deviceLost(id):
            devices.removeAll { $0.id == id }

        case let .incomingOffer(transfer, offer):
            knownNames[offer.sender] = offer.senderName
            let item = transferFor(transfer, .receiving, offer.senderName, offer.sender, "Waiting for you to accept")
            item.fileCount = offer.fileCount
            item.totalSize = offer.totalSize
            let prompt = OfferPrompt(transferId: transfer, senderId: offer.sender, senderName: offer.senderName,
                                     shortFingerprint: offer.senderShortFingerprint, fileCount: offer.fileCount,
                                     totalSize: offer.totalSize, names: offer.names, senderTrusted: isTrusted(offer.sender))
            offers.append(prompt)
            onOfferArrived?(prompt)
        case let .offerAutoAccepted(transfer, offer):
            knownNames[offer.sender] = offer.senderName
            let item = transferFor(transfer, .receiving, offer.senderName, offer.sender, Format.files(offer.fileCount))
            item.fileCount = offer.fileCount
            item.totalSize = offer.totalSize
        case let .offerResolved(transfer, accepted, _):
            resolvedOffers.insert(transfer)
            offers.removeAll { $0.transferId == transfer }
            offersWaitingForTrust = offersWaitingForTrust.filter { $0.value.transferId != transfer }
            onOfferClosed?(transfer)
            if accepted, let item = transfersById[transfer], item.direction == .receiving {
                item.apply(Wording.inProgress(.receiving, item.deviceName, Format.files(item.fileCount)))
            }
        case let .sendStarted(transfer, _, fileCount, totalSize, skipped):
            if let item = transfersById[transfer] {
                item.fileCount = fileCount
                item.totalSize = totalSize
                let skippedText = skipped.isEmpty ? "" : " · \(skipped.count) skipped"
                item.apply(Wording.inProgress(.sending, item.deviceName,
                                              "\(Format.files(fileCount)) · \(Format.size(totalSize))\(skippedText)"))
            }

        case let .transferProgress(transfer, done, total, speed):
            transfersById[transfer]?.progress(done: done, total: total, bytesPerSecond: speed)
        case let .fileFinished(transfer, path, failure):
            if let failure, let item = transfersById[transfer] {
                item.failedFiles.append((path: path, failure: failure))
            }
        case let .transferFinished(transfer, direction, outcome):
            if let item = transfersById[transfer] {
                let facts = TransferFacts(direction: direction, deviceName: item.deviceName, fileCount: item.fileCount,
                                          totalSize: item.totalSize, elapsed: Date().timeIntervalSince(item.startedAt),
                                          failedFiles: item.failedFiles, receiveFolder: receiveFolder)
                item.apply(Wording.finished(facts, outcome))
                hasActiveTransfers = transfers.contains { $0.isActive }
                onTransferEnded?(item)
            }

        case let .verificationCode(device, code, requestedByPeer):
            verification = VerificationPrompt(deviceId: device, deviceName: nameOf(device), code: code, requestedByPeer: requestedByPeer)
        case let .verificationFinished(device, matched):
            if verification?.deviceId == device {
                verification = nil
            }
            // The offer that started it is still waiting for an answer.
            if let offer = offersWaitingForTrust.removeValue(forKey: device), !resolvedOffers.contains(offer.transferId) {
                let again = OfferPrompt(transferId: offer.transferId, senderId: offer.senderId, senderName: offer.senderName,
                                        shortFingerprint: offer.shortFingerprint, fileCount: offer.fileCount,
                                        totalSize: offer.totalSize, names: offer.names, senderTrusted: matched)
                offers.insert(again, at: 0)
            }
        case .trustChanged:
            refreshTrusted()
            for device in core.devices() {
                upsert(device)
            }

        case let .error(_, message):
            lastError = message
        }

        // Name, receiving and port changes don't have their own events.
        switch event {
        case .error, .deviceFound, .trustChanged:
            refreshThisDevice()
        default:
            break
        }
    }

    // MARK: - Helpers

    private func attempt(_ command: () throws -> Void) {
        do {
            try command()
        } catch {
            lastError = Wording.message(error)
        }
    }

    private func refreshTrusted() {
        let list = core.trustedDevices()
        for device in list {
            knownNames[device.id] = device.name
        }
        trustedDevices = list.map { TrustedItem($0) }
    }

    /// Trusted devices first, then by name.
    private func upsert(_ device: Device) {
        knownNames[device.id] = device.name
        var list = devices
        list.removeAll { $0.id == device.id }
        list.append(DeviceItem(device))
        list.sort { a, b in
            if a.isTrusted != b.isTrusted {
                return a.isTrusted
            }
            return a.name.localizedCaseInsensitiveCompare(b.name) == .orderedAscending
        }
        devices = list
    }

    private func add(_ item: TransferItem) {
        transfersById[item.id] = item
        transfers.insert(item, at: 0)
        hasActiveTransfers = true
    }

    private func transferFor(_ id: String, _ direction: Direction, _ deviceName: String, _ deviceId: String,
                             _ what: String) -> TransferItem {
        if let item = transfersById[id] {
            return item
        }
        let item = TransferItem(id: id, direction: direction, deviceName: deviceName, deviceId: deviceId, what: what)
        add(item)
        return item
    }

    /// Moves each event from the core's event thread to the main thread.
    private final class Listener: EventListener, @unchecked Sendable {
        weak var model: AppModel?

        func onEvent(event: Event) {
            guard let model else {
                return
            }
            model.post { [weak model] in
                model?.handle(event)
            }
        }
    }
}
