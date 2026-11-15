import Foundation
import PassaCore
import XCTest

/// A main thread for tests: the test runs posted work in order, when it chooses.
final class Pump {
    private let condition = NSCondition()
    private var queue: [() -> Void] = []

    func post(_ work: @escaping () -> Void) {
        condition.lock()
        queue.append(work)
        condition.signal()
        condition.unlock()
    }

    /// Runs whatever is queued now.
    func pumpPending() {
        while let work = take(until: nil) {
            work()
        }
    }

    /// Runs posted work until `done` holds.
    func pumpUntil(_ what: String, _ done: () -> Bool) throws {
        let deadline = Date().addingTimeInterval(30)
        while !done() {
            guard let work = take(until: deadline) else {
                throw TestError("Timed out waiting for: \(what)")
            }
            work()
        }
    }

    /// The next piece of work, waiting until `deadline` (or not at all).
    private func take(until deadline: Date?) -> (() -> Void)? {
        condition.lock()
        defer { condition.unlock() }
        while queue.isEmpty {
            guard let deadline, condition.wait(until: deadline) else {
                return nil
            }
        }
        return queue.removeFirst()
    }
}

/// The key store, in memory.
final class MemorySecrets: SecretStore, @unchecked Sendable {
    private let lock = NSLock()
    private var values: [String: Data] = [:]

    func get(key: String) throws -> Data? { lock.withLock { values[key] } }

    func set(key: String, value: Data) throws { lock.withLock { values[key] = value } }

    func delete(key: String) throws { _ = lock.withLock { values.removeValue(forKey: key) } }
}

struct TestError: Error, CustomStringConvertible {
    let description: String
    init(_ description: String) { self.description = description }
}

func tempDir() throws -> URL {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("passa-kit-" + UUID().uuidString)
    try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    return url
}

/// Polls `done` until it holds, for state the core changes on its own thread.
func eventually(_ what: String, _ done: () -> Bool) throws {
    let deadline = Date().addingTimeInterval(10)
    while !done() {
        if Date() > deadline {
            throw TestError("Timed out waiting for: \(what)")
        }
        Thread.sleep(forTimeInterval: 0.025)
    }
}
