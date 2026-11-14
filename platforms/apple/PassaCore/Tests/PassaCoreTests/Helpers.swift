import Foundation
import PassaCore
import XCTest

/// Collects events from the core's event thread.
final class Listener: EventListener, @unchecked Sendable {
    private let condition = NSCondition()
    private var events: [Event] = []

    func onEvent(event: Event) {
        condition.lock()
        events.append(event)
        condition.signal()
        condition.unlock()
    }

    /// Waits for the first event `pick` returns a value for.
    func waitFor<T>(_ pick: (Event) -> T?) throws -> T {
        var seen: [Event] = []
        let deadline = Date().addingTimeInterval(30)
        condition.lock()
        defer { condition.unlock() }
        while true {
            while events.isEmpty {
                if !condition.wait(until: deadline) {
                    throw TestError("No matching event. Seen:\n" + seen.map { "\($0)" }.joined(separator: "\n"))
                }
            }
            let event = events.removeFirst()
            seen.append(event)
            if let found = pick(event) {
                return found
            }
        }
    }
}

/// The key store, in memory. The apps will use the Keychain.
final class MemorySecrets: SecretStore, @unchecked Sendable {
    private let lock = NSLock()
    private var values: [String: Data] = [:]

    var count: Int { lock.withLock { values.count } }

    func get(key: String) throws -> Data? { lock.withLock { values[key] } }

    func set(key: String, value: Data) throws { lock.withLock { values[key] = value } }

    func delete(key: String) throws { _ = lock.withLock { values.removeValue(forKey: key) } }
}

struct TestError: Error, CustomStringConvertible {
    let description: String
    init(_ description: String) { self.description = description }
}

func tempDir() throws -> URL {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("passa-test-" + UUID().uuidString)
    try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    return url
}

/// A node on loopback with no network discovery.
func config(_ dataDir: URL, _ name: String, receiveFolder: URL?) -> CoreConfig {
    CoreConfig(
        dataDir: dataDir.path,
        defaultDeviceName: name,
        deviceType: .laptop,
        os: "macos",
        appVersion: "0.0.0-test",
        discovery: .external,
        bindAddress: "127.0.0.1",
        port: 0,
        defaultReceiveFolder: receiveFolder?.path
    )
}

func waitForPort(_ core: PassaCore) throws -> UInt16 {
    for _ in 0..<400 {
        if let port = core.thisDevice().port {
            return port
        }
        Thread.sleep(forTimeInterval: 0.025)
    }
    throw TestError("the core didn't start listening")
}

/// Connects by address and returns the device it found.
func connect(_ core: PassaCore, _ events: Listener, port: UInt16) throws -> Device {
    try core.connectAddress(address: "127.0.0.1:\(port)")
    return try events.waitFor {
        if case let .deviceFound(device) = $0 { return device }
        return nil
    }
}

/// A passa-cli process: the other device.
final class Cli {
    private let process = Process()
    private let condition = NSCondition()
    private var lines: [String] = []
    private var output: [String] = []
    private var partial = ""

    /// passa-cli, built by scripts/build-apple.sh. PASSA_CLI overrides it.
    private static func binary() throws -> URL {
        if let path = ProcessInfo.processInfo.environment["PASSA_CLI"], !path.isEmpty {
            return URL(fileURLWithPath: path)
        }
        // platforms/apple/PassaCore/generated/passa-cli-path.txt
        let recorded = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .appendingPathComponent("generated/passa-cli-path.txt")
        let path = try String(contentsOf: recorded, encoding: .utf8)
        return URL(fileURLWithPath: path.trimmingCharacters(in: .whitespacesAndNewlines))
    }

    private init(_ dataDir: URL, _ command: [String]) throws {
        process.executableURL = try Cli.binary()
        process.arguments = [
            "--data-dir", dataDir.path, "--bind", "127.0.0.1", "--port", "0",
            "--no-mdns", "--no-udp", "--name", "Cli",
        ] + command
        let pipe = Pipe()
        process.standardOutput = pipe
        process.standardError = pipe
        pipe.fileHandleForReading.readabilityHandler = { [weak self] handle in
            let data = handle.availableData
            guard let self, !data.isEmpty else { return }
            self.condition.lock()
            self.partial += String(decoding: data, as: UTF8.self)
            while let newline = self.partial.firstIndex(of: "\n") {
                self.lines.append(String(self.partial[..<newline]))
                self.partial = String(self.partial[self.partial.index(after: newline)...])
            }
            self.condition.broadcast()
            self.condition.unlock()
        }
        try process.run()
    }

    deinit {
        if process.isRunning { process.terminate() }
    }

    /// `passa-cli listen`, accepting one transfer. Returns the node and its port.
    static func listen(_ dataDir: URL, folder: URL) throws -> (Cli, UInt16) {
        let cli = try Cli(dataDir, ["listen", "--folder", folder.path, "--accept-all", "--once"])
        let line = try cli.waitForLine("Listening on port ")
        guard let port = line.split(separator: " ").last.flatMap({ UInt16($0) }) else {
            throw TestError("no port in \"\(line)\"")
        }
        return (cli, port)
    }

    /// `passa-cli send <address> <paths>`.
    static func send(_ dataDir: URL, port: UInt16, _ paths: URL...) throws -> Cli {
        try Cli(dataDir, ["send", "127.0.0.1:\(port)"] + paths.map(\.path))
    }

    func waitForLine(_ text: String) throws -> String {
        let deadline = Date().addingTimeInterval(30)
        condition.lock()
        defer { condition.unlock() }
        while true {
            while lines.isEmpty {
                if !condition.wait(until: deadline) {
                    throw TestError("passa-cli printed no line containing \"\(text)\". Output:\n" + output.joined(separator: "\n"))
                }
            }
            let line = lines.removeFirst()
            output.append(line)
            if line.contains(text) {
                return line
            }
        }
    }

    /// Waits for the process to exit and returns its exit code.
    func waitForExit() throws -> Int32 {
        let deadline = Date().addingTimeInterval(30)
        while process.isRunning {
            if Date() > deadline {
                throw TestError("passa-cli didn't exit. Output:\n" + allOutput())
            }
            Thread.sleep(forTimeInterval: 0.05)
        }
        return process.terminationStatus
    }

    func allOutput() -> String {
        condition.lock()
        defer { condition.unlock() }
        return (output + lines + [partial]).joined(separator: "\n")
    }
}
