import Foundation
import PassaCore
@testable import PassaKit
import XCTest

/// Two models on loopback, doing what the app's screens do (like the
/// Windows app's ViewModelTests.cs).
final class ModelTests: XCTestCase {
    private var dir: URL!
    private let pump = Pump()

    override func setUpWithError() throws {
        dir = try tempDir()
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: dir)
    }

    private func makeModel(_ name: String) throws -> AppModel {
        let config = CoreConfig(
            dataDir: dir.appendingPathComponent(name).path,
            defaultDeviceName: name,
            deviceType: .laptop,
            os: "macos",
            appVersion: "0.0.0-test",
            discovery: .external,
            bindAddress: "127.0.0.1",
            port: 0,
            defaultReceiveFolder: dir.appendingPathComponent(name + "-inbox").path
        )
        let pump = self.pump
        let model = try AppModel(config: config, secrets: MemorySecrets(), post: { pump.post($0) })
        model.start()
        return model
    }

    /// The port appears once the core has bound its socket; nothing announces it.
    private func waitForPort(_ model: AppModel) throws -> UInt16 {
        for _ in 0..<400 {
            model.refreshThisDevice()
            pump.pumpPending()
            if let port = model.port, port > 0 {
                return port
            }
            Thread.sleep(forTimeInterval: 0.025)
        }
        throw TestError("the core didn't start listening")
    }

    private func file(_ name: String, size: Int) throws -> String {
        let url = dir.appendingPathComponent(name)
        try Data(repeating: 7, count: size).write(to: url)
        return url.path
    }

    /// Sender connected to receiver by address, as on the pairing screen.
    private func pair() throws -> (sender: AppModel, receiver: AppModel, device: DeviceItem) {
        let receiver = try makeModel("Studio PC")
        let sender = try makeModel("Office MacBook")
        let port = try waitForPort(receiver)
        sender.connect(address: "127.0.0.1:\(port)")
        try pump.pumpUntil("device found") { !sender.devices.isEmpty }
        return (sender, receiver, sender.devices[0])
    }

    func testSendAcceptAndFinish() throws {
        let (sender, receiver, device) = try pair()
        XCTAssertEqual(receiver.thisDeviceName, "Studio PC")
        XCTAssertTrue(receiver.receiveFolder?.hasSuffix("Studio PC-inbox") ?? false)

        let notes = try file("Notes.pdf", size: 50_000)
        XCTAssertTrue(sender.send(to: device, paths: [notes]), sender.lastError ?? "")
        let outgoing = sender.transfers[0]
        // Found by address: the name arrives with the first transfer, so
        // until then it's "Device XXXX".
        XCTAssertEqual(outgoing.title, "Sending to \(device.name)")
        XCTAssertEqual(outgoing.deviceId, device.id)

        try pump.pumpUntil("offer prompt") { receiver.currentPrompt != nil }
        guard case let .offer(offer) = receiver.currentPrompt else {
            return XCTFail("expected an offer, got \(String(describing: receiver.currentPrompt))")
        }
        XCTAssertEqual(offer.title, "Office MacBook wants to send you 1 file")
        XCTAssertEqual(offer.namesText, "Notes.pdf")
        XCTAssertFalse(offer.senderTrusted)
        receiver.respond(to: offer, accept: true)
        XCTAssertNil(receiver.currentPrompt)

        let incoming = receiver.transfers[0]
        try pump.pumpUntil("both finished") { !incoming.isActive && !outgoing.isActive }
        XCTAssertEqual(incoming.title, "Received 1 file from Office MacBook")
        XCTAssertEqual(incoming.detail, "Saved in Studio PC-inbox")
        XCTAssertEqual(incoming.severity, .done)
        XCTAssertEqual(incoming.followUp, .showInFinder)
        XCTAssertEqual(outgoing.title, "Sent 1 file to \(device.name)")
        XCTAssertFalse(sender.hasActiveTransfers)
        XCTAssertTrue(FileManager.default.fileExists(atPath: dir.appendingPathComponent("Studio PC-inbox/Notes.pdf").path))
    }

    func testDeclineShowsOnTheSender() throws {
        let (sender, receiver, device) = try pair()
        let report = try file("Report.docx", size: 10)
        sender.send(to: device, paths: [report])

        try pump.pumpUntil("offer prompt") { !receiver.offers.isEmpty }
        receiver.respond(to: receiver.offers[0], accept: false)
        let outgoing = sender.transfers[0]
        try pump.pumpUntil("sender finished") { !outgoing.isActive }
        XCTAssertEqual(outgoing.title, "\(device.name) declined")
        XCTAssertEqual(outgoing.severity, .neutral)
        XCTAssertEqual(receiver.transfers[0].title, "You declined files from Office MacBook")
    }

    /// "Trust…" on an offer: compare codes, then the offer comes back, and
    /// the sender is trusted.
    func testTrustFromAnOffer() throws {
        let (sender, receiver, device) = try pair()
        let photo = try file("Photo.jpg", size: 1_000)
        sender.send(to: device, paths: [photo])
        try pump.pumpUntil("offer prompt") { !receiver.offers.isEmpty }
        let offer = receiver.offers[0]

        receiver.trustFromOffer(offer)
        XCTAssertTrue(receiver.offers.isEmpty)
        try pump.pumpUntil("codes on both screens") { receiver.verification != nil && sender.verification != nil }
        guard case let .verification(code) = receiver.currentPrompt else {
            return XCTFail("expected the verification code first")
        }
        XCTAssertFalse(code.requestedByPeer)
        XCTAssertEqual(code.deviceName, "Office MacBook")
        XCTAssertTrue(sender.verification?.requestedByPeer ?? false)
        XCTAssertEqual(sender.verification?.code, code.code)

        receiver.answerVerification(matched: true)
        try pump.pumpUntil("offer back") { !receiver.offers.isEmpty && receiver.isTrusted(offer.senderId) }
        XCTAssertEqual(receiver.offers[0].transferId, offer.transferId)
        XCTAssertTrue(receiver.offers[0].senderTrusted)
        try pump.pumpUntil("code closed on the sender") { sender.verification == nil }

        receiver.respond(to: receiver.offers[0], accept: true)
        let outgoing = sender.transfers[0]
        try pump.pumpUntil("sent") { !outgoing.isActive }
        XCTAssertEqual(outgoing.severity, .done)
        XCTAssertEqual(receiver.trustedDevices.map(\.name), ["Office MacBook"])
    }

    func testSettingsChanges() throws {
        let model = try makeModel("Office MacBook")
        model.rename("  Anna's MacBook  ")
        XCTAssertEqual(model.thisDeviceName, "Anna's MacBook")
        model.setReceiving(false)
        XCTAssertFalse(model.receiving)
        let folder = dir.appendingPathComponent("Elsewhere").path
        model.setReceiveFolder(folder)
        XCTAssertEqual(model.receiveFolder, folder)
        XCTAssertEqual(model.shortFingerprint.count, 4)
        XCTAssertTrue(model.fingerprint.hasPrefix(model.shortFingerprint))

        // The core catches up and keeps them.
        try eventually("the core applied the settings") {
            model.refreshThisDevice()
            return model.thisDeviceName == "Anna's MacBook" && !model.receiving && model.receiveFolder == folder
        }
    }

    func testCommandErrorsSetLastError() throws {
        let model = try makeModel("Office MacBook")
        model.untrust("not-a-device")
        XCTAssertNotNil(model.lastError)
        XCTAssertFalse(model.lastError?.contains("CoreError") ?? true, model.lastError ?? "")
    }
}
