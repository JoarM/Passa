import Foundation
import PassaCore
@testable import PassaKit
import XCTest

/// The same expectations as the Windows app's LogicTests.cs: both apps say
/// the same things.
final class FormatTests: XCTestCase {
    func testSizesUseDecimalUnitsLikePassaCli() {
        XCTAssertEqual(Format.size(12), "12 B")
        XCTAssertEqual(Format.size(1_500), "1.5 KB")
        XCTAssertEqual(Format.size(320_000), "320 KB")
        XCTAssertEqual(Format.size(18_000_000), "18 MB")
        XCTAssertEqual(Format.size(2_200_000_000), "2.2 GB")
    }

    func testSpeedAndTimeLeft() {
        XCTAssertEqual(Format.speed(112_400_000), "112.4 MB/s")
        XCTAssertEqual(Format.speed(320_000), "320 KB/s")
        XCTAssertEqual(Format.timeLeft(done: 1_400_000_000, total: 2_200_000_000, bytesPerSecond: 100_000_000), "8 s left")
        XCTAssertEqual(Format.timeLeft(done: 0, total: 18_000_000_000, bytesPerSecond: 100_000_000), "About 3 min left")
        XCTAssertEqual(Format.timeLeft(done: 0, total: 100, bytesPerSecond: 0), "")
        // Between 10 s and a minute, in steps of 5 s.
        XCTAssertEqual(Format.timeLeft(done: 0, total: 2_330_000_000, bytesPerSecond: 100_000_000), "About 25 s left")
        XCTAssertEqual(Format.timeLeft(done: 0, total: 5_900_000_000, bytesPerSecond: 100_000_000), "About 1 min left")
    }

    func testTimeLeftChangesOnlyEveryFewSeconds() {
        let item = TransferItem(id: "t", direction: .receiving, deviceName: "Studio PC", deviceId: "pc", what: "Big.iso")
        item.progress(done: 0, total: 3_000_000_000, bytesPerSecond: 100_000_000, now: 0)
        XCTAssertEqual(item.speedText, "100.0 MB/s · About 30 s left")
        // A burst of speed a second later doesn't move it yet…
        item.progress(done: 100_000_000, total: 3_000_000_000, bytesPerSecond: 200_000_000, now: 1)
        XCTAssertEqual(item.speedText, "200.0 MB/s · About 30 s left")
        // …five seconds after it was shown, it does.
        item.progress(done: 600_000_000, total: 3_000_000_000, bytesPerSecond: 200_000_000, now: 5)
        XCTAssertEqual(item.speedText, "200.0 MB/s · About 10 s left")
    }

    func testNamesListTheFirstThree() {
        XCTAssertEqual(Format.names(["Notes.pdf"]), "Notes.pdf")
        XCTAssertEqual(Format.names(["Holiday.jpg", "Beach.jpg", "Notes.pdf"]), "Holiday.jpg, Beach.jpg and Notes.pdf")
        XCTAssertEqual(Format.names(["A", "B", "C", "D"]), "A, B, C and more")
        XCTAssertEqual(Format.names([]), "")
    }

    func testDeviceSubtitleShowsTrustOrType() {
        XCTAssertEqual(Format.deviceSubtitle(.phone, .trusted, "K7QX"), "Trusted · K7QX")
        XCTAssertEqual(Format.deviceSubtitle(.phone, .unknown, "PZ4D"), "Phone · PZ4D")
    }

    func testCodesAndPaths() {
        XCTAssertEqual(Format.verificationCode("482913"), "482 913")
        XCTAssertEqual(Format.lastComponent("/Users/anna/Downloads/Passa/"), "Passa")
        XCTAssertEqual(Format.lastComponent("/Users/anna/Notes.pdf"), "Notes.pdf")
    }

    func testTrustedSinceAndLastSeen() {
        let since = Int64(Date(timeIntervalSince1970: 1_763_078_400).timeIntervalSince1970 * 1000)
        let now = Date()
        let trusted = TrustedItem(TrustedDevice(id: "a", shortFingerprint: "K7QX", name: "Anna's iPhone", trust: .trusted,
                                                sinceUnixMs: since, lastSeenUnixMs: Int64(now.timeIntervalSince1970 * 1000)), now: now)
        XCTAssertTrue(trusted.detail.hasPrefix("K7QX · trusted since "))
        XCTAssertTrue(trusted.detail.hasSuffix(" · seen today"), trusted.detail)
        let blocked = TrustedItem(TrustedDevice(id: "b", shortFingerprint: "PZ4D", name: "Erik's Pixel", trust: .blocked,
                                                sinceUnixMs: since, lastSeenUnixMs: nil))
        XCTAssertTrue(blocked.isBlocked)
        XCTAssertTrue(blocked.detail.hasSuffix("its offers are declined without asking you"))
    }
}

final class WordingTests: XCTestCase {
    private func facts(_ direction: Direction, _ failed: [(path: String, failure: FileFailure)] = []) -> TransferFacts {
        TransferFacts(direction: direction, deviceName: "Anna's iPhone", fileCount: 3, totalSize: 18_000_000, elapsed: 2,
                      failedFiles: failed, receiveFolder: "/Users/anna/Downloads/Passa")
    }

    func testCompletedTransfers() {
        let sent = Wording.finished(facts(.sending), .completed(filesSucceeded: 3, filesFailed: 0))
        XCTAssertEqual(sent.title, "Sent 3 files to Anna's iPhone")
        XCTAssertEqual(sent.detail, "18 MB in 2 s")
        XCTAssertEqual(sent.severity, .done)

        let received = Wording.finished(facts(.receiving), .completed(filesSucceeded: 3, filesFailed: 0))
        XCTAssertEqual(received.title, "Received 3 files from Anna's iPhone")
        XCTAssertEqual(received.detail, "Saved in Passa")
        XCTAssertEqual(received.followUp, .showInFinder)
    }

    func testPartlyFailedNamesTheFile() {
        let text = Wording.finished(facts(.sending, [(path: "Docs/Notes.pdf", failure: .readFailed)]),
                                    .completed(filesSucceeded: 2, filesFailed: 1))
        XCTAssertEqual(text.title, "Sent 2 of 3 files to Anna's iPhone")
        XCTAssertEqual(text.detail, "Notes.pdf couldn't be read. It may have changed while sending.")
        XCTAssertEqual(text.severity, .needsALook)
    }

    func testDeclinesAndCancels() {
        XCTAssertEqual(Wording.finished(facts(.sending), .declined(status: .declined, reason: .user)).title,
                       "Anna's iPhone declined")
        XCTAssertEqual(Wording.finished(facts(.sending), .declined(status: .insufficientSpace, reason: .unspecified)).title,
                       "Anna's iPhone doesn't have enough space")
        XCTAssertEqual(Wording.finished(facts(.receiving), .declined(status: .declined, reason: .user)).title,
                       "You declined files from Anna's iPhone")
        XCTAssertEqual(Wording.finished(facts(.receiving), .cancelled(byPeer: true)).title,
                       "Anna's iPhone cancelled the transfer")
        XCTAssertEqual(Wording.finished(facts(.sending), .cancelled(byPeer: false)).title,
                       "You cancelled sending to Anna's iPhone")
    }

    func testFailuresSayWhatToDo() {
        let unreachable = Wording.finished(facts(.sending), .failed(error: .unreachable))
        XCTAssertEqual(unreachable.title, "Couldn't reach Anna's iPhone")
        XCTAssertEqual(unreachable.followUp, .networkHelp)

        let mismatch = Wording.finished(facts(.sending), .failed(error: .identityMismatch))
        XCTAssertEqual(mismatch.title, "This isn't the device you expected")
        XCTAssertTrue(mismatch.detail.contains("nothing was sent"))

        XCTAssertEqual(Wording.finished(facts(.receiving), .failed(error: .connectionLost)).title, "The connection was lost")
    }

    func testCommandErrorsAreWords() {
        XCTAssertEqual(Wording.message(CoreError.UnknownDevice), "That device isn't nearby any more.")
        XCTAssertTrue(Wording.message(CoreError.NotConnected).contains("QR code"))
    }
}

final class StateTests: XCTestCase {
    func testAppStateRoundTripAndDamagedFileStartsOver() throws {
        let dir = try tempDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        XCTAssertEqual(AppState.load(from: dir), AppState())

        var state = AppState()
        state.firstRunDone = true
        state.receiveFolderBookmark = Data([1, 2, 3])
        state.save(to: dir)
        XCTAssertEqual(AppState.load(from: dir), state)

        try Data("not json".utf8).write(to: AppState.url(in: dir))
        XCTAssertEqual(AppState.load(from: dir), AppState())
    }

    func testKeychainRoundTrip() throws {
        let store = KeychainSecretStore(service: "app.passa.tests." + UUID().uuidString)
        defer { try? store.delete(key: "identity") }
        do {
            XCTAssertNil(try store.get(key: "identity"))
            try store.set(key: "identity", value: Data([1, 2, 3]))
        } catch {
            // A CI machine may have no unlocked login keychain.
            throw XCTSkip("No usable Keychain here: \(error)")
        }
        XCTAssertEqual(try store.get(key: "identity"), Data([1, 2, 3]))
        try store.set(key: "identity", value: Data([4]))
        XCTAssertEqual(try store.get(key: "identity"), Data([4]))
        try store.delete(key: "identity")
        XCTAssertNil(try store.get(key: "identity"))
        try store.delete(key: "identity")
    }
}
