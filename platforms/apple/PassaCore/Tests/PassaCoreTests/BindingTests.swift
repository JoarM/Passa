import Foundation
import PassaCore
import XCTest

/// Loads passa_ffi through the generated Swift bindings and transfers files
/// with a passa-cli process as the other device (roadmap.md, Milestone 6).
final class BindingTests: XCTestCase {
    private var dir: URL!

    override func setUpWithError() throws {
        dir = try tempDir()
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: dir)
    }

    private func path(_ parts: String...) -> URL {
        parts.reduce(dir) { $0.appendingPathComponent($1) }
    }

    private let oneFile = TransferOutcome.completed(filesSucceeded: 1, filesFailed: 0)

    func testLibraryLoads() {
        XCTAssertFalse(coreVersion().isEmpty)
        XCTAssertTrue(transferErrorMessage(error: .unreachable).contains("firewall"))
    }

    func testIdentityIsKeptInTheSecretStore() throws {
        let secrets = MemorySecrets()
        let first = try PassaCore(config: config(path("a"), "A", receiveFolder: dir), listener: Listener(), secrets: secrets)
            .thisDevice()
        XCTAssertEqual(first.id.count, 52)
        XCTAssertTrue(first.fingerprint.hasPrefix(first.shortFingerprint))
        XCTAssertEqual(secrets.count, 1)
        let again = try PassaCore(config: config(path("b"), "A", receiveFolder: dir), listener: Listener(), secrets: secrets)
        XCTAssertEqual(again.thisDevice().id, first.id)
    }

    func testSendsToCliPeer() throws {
        let inbox = path("inbox")
        let (cli, port) = try Cli.listen(path("cli"), folder: inbox)

        let album = path("outbox", "Album")
        try FileManager.default.createDirectory(at: album, withIntermediateDirectories: true)
        try Data("alpha".utf8).write(to: album.appendingPathComponent("a.txt"))
        try Data(repeating: 7, count: 300_000).write(to: album.appendingPathComponent("b.bin"))

        let events = Listener()
        let core = try PassaCore(config: config(path("core"), "Swift", receiveFolder: path("unused")), listener: events, secrets: MemorySecrets())
        core.start()
        let device = try connect(core, events, port: port)

        let transfer = try core.send(device: device.id, items: [.path(path: album.path)])
        let (direction, outcome) = try events.waitFor { event -> (Direction, TransferOutcome)? in
            if case let .transferFinished(t, direction, outcome) = event, t == transfer { return (direction, outcome) }
            return nil
        }
        XCTAssertEqual(direction, .sending)
        guard case let .completed(_, filesFailed) = outcome else {
            return XCTFail("not completed: \(outcome)")
        }
        XCTAssertEqual(filesFailed, 0)

        XCTAssertEqual(try cli.waitForExit(), 0, cli.allOutput())
        XCTAssertEqual(try String(contentsOf: inbox.appendingPathComponent("Album/a.txt"), encoding: .utf8), "alpha")
        XCTAssertEqual(try Data(contentsOf: inbox.appendingPathComponent("Album/b.bin")).count, 300_000)
    }

    func testReceivesFromCliPeer() throws {
        let inbox = path("inbox")
        let events = Listener()
        let core = try PassaCore(config: config(path("core"), "Swift", receiveFolder: inbox), listener: events, secrets: MemorySecrets())
        core.start()
        let port = try waitForPort(core)

        let file = path("hello.txt")
        try Data("hello from the CLI".utf8).write(to: file)
        let cli = try Cli.send(path("cli"), port: port, file)

        let (transfer, offer) = try events.waitFor { event -> (String, OfferSummary)? in
            if case let .incomingOffer(transfer, offer) = event { return (transfer, offer) }
            return nil
        }
        XCTAssertEqual(offer.senderName, "Cli")
        XCTAssertEqual(offer.fileCount, 1)
        XCTAssertEqual(offer.names, ["hello.txt"])
        try core.respondToOffer(transferId: transfer, accept: true)

        let (direction, outcome) = try events.waitFor { event -> (Direction, TransferOutcome)? in
            if case let .transferFinished(t, direction, outcome) = event, t == transfer { return (direction, outcome) }
            return nil
        }
        XCTAssertEqual(direction, .receiving)
        XCTAssertEqual(outcome, oneFile)
        XCTAssertEqual(try cli.waitForExit(), 0, cli.allOutput())
        XCTAssertEqual(try String(contentsOf: inbox.appendingPathComponent("hello.txt"), encoding: .utf8), "hello from the CLI")
    }

    func testSendsThroughASwiftStorageProvider() throws {
        let inbox = path("inbox")
        let (cli, port) = try Cli.listen(path("cli"), folder: inbox)

        let source = path("picked.bin")
        try Data(repeating: 1, count: 50_000).write(to: source)
        let storage = AppStorage(sources: ["file-picker://picked": source])
        let events = Listener()
        let core = try PassaCore.withStorage(config: config(path("core"), "iPhone", receiveFolder: nil), listener: events, storage: storage, secrets: MemorySecrets())
        core.start()
        let device = try connect(core, events, port: port)

        let transfer = try core.send(device: device.id, items: [
            .handle(sourceId: "file-picker://picked", relativePath: "Shared/picked.bin", size: 50_000, modifiedUnixMs: nil),
        ])
        let outcome = try events.waitFor { event -> TransferOutcome? in
            if case let .transferFinished(t, _, outcome) = event, t == transfer { return outcome }
            return nil
        }
        XCTAssertEqual(outcome, oneFile)
        XCTAssertEqual(try cli.waitForExit(), 0, cli.allOutput())
        XCTAssertEqual(try Data(contentsOf: inbox.appendingPathComponent("Shared/picked.bin")), try Data(contentsOf: source))

        // The source is released on a background thread once it's sent.
        let deadline = Date().addingTimeInterval(5)
        while storage.released.isEmpty, Date() < deadline { Thread.sleep(forTimeInterval: 0.025) }
        XCTAssertEqual(storage.released, ["file-picker://picked"])
    }

    func testErrorsBecomeExceptions() throws {
        let core = try PassaCore(config: config(dir, "A", receiveFolder: dir), listener: Listener(), secrets: MemorySecrets())
        XCTAssertThrowsError(try core.send(device: "not-a-device", items: [])) { error in
            guard case CoreError.InvalidArgument = error else { return XCTFail("\(error)") }
        }
        XCTAssertThrowsError(try core.respondToOffer(transferId: "xyz", accept: true)) { error in
            XCTAssertEqual(error as? CoreError, .UnknownTransfer)
        }
        XCTAssertThrowsError(try core.trustDevice(device: String(repeating: "a", count: 52))) { error in
            XCTAssertEqual(error as? CoreError, .NotConnected)
        }
        var bad = config(path("b"), "A", receiveFolder: dir)
        bad.bindAddress = "not-an-ip"
        XCTAssertThrowsError(try PassaCore(config: bad, listener: Listener(), secrets: MemorySecrets())) { error in
            guard case CoreError.InvalidArgument = error else { return XCTFail("\(error)") }
        }
    }

    func testErrorsFromSwiftCallbacksReachTheCore() {
        // A key store that fails, e.g. the Keychain refusing.
        XCTAssertThrowsError(try PassaCore(config: config(dir, "A", receiveFolder: dir), listener: Listener(), secrets: FailingSecrets())) { error in
            guard case let CoreError.Identity(detail) = error else { return XCTFail("\(error)") }
            XCTAssertTrue(detail.contains("key store unavailable"), detail)
        }
    }
}

private final class FailingSecrets: SecretStore, @unchecked Sendable {
    func get(key: String) throws -> Data? { throw StorageError.Io(detail: "key store unavailable") }
    func set(key: String, value: Data) throws { throw StorageError.Io(detail: "key store unavailable") }
    func delete(key: String) throws { throw StorageError.Io(detail: "key store unavailable") }
}

/// Like the iOS app's provider: sources are IDs it maps to files.
private final class AppStorage: StorageProvider, @unchecked Sendable {
    private let sources: [String: URL]
    private let lock = NSLock()
    private var releasedIds: [String] = []

    init(sources: [String: URL]) { self.sources = sources }

    var released: [String] { lock.withLock { releasedIds } }

    func openSource(sourceId: String) throws -> PlatformFile {
        guard let url = sources[sourceId] else { throw StorageError.NotFound }
        return .path(path: url.path)
    }

    func releaseSource(sourceId: String) { lock.withLock { releasedIds.append(sourceId) } }

    func createDirectory(transfer: String, relativePath: String) throws { throw StorageError.Unsupported }
    func createOutput(transfer: String, relativePath: String, size: UInt64) throws -> OutputFile { throw StorageError.Unsupported }
    func commitOutput(outputId: String, modifiedUnixMs: Int64?) throws -> String { throw StorageError.Unsupported }
    func discardOutput(outputId: String) {}
    func endTransfer(transfer: String) {}
    func freeSpace() -> UInt64? { nil }
}
