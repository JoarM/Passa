import Foundation

/// The app's own small state, next to the core's settings: things the core
/// doesn't need to know, such as whether the first run is done.
public struct AppState: Codable, Equatable {
    public var firstRunDone = false
    /// The receive folder the user chose, as a security-scoped bookmark
    /// (sandboxed macOS app). Nil means the default folder.
    public var receiveFolderBookmark: Data?

    public init() {}

    static func url(in dataFolder: URL) -> URL {
        dataFolder.appendingPathComponent("apple-app.json")
    }

    /// Losing this only shows the welcome screen again, so a missing or
    /// damaged file starts over.
    public static func load(from dataFolder: URL) -> AppState {
        guard let data = try? Data(contentsOf: url(in: dataFolder)),
              let state = try? JSONDecoder().decode(AppState.self, from: data) else {
            return AppState()
        }
        return state
    }

    /// Not worth bothering the user about if it fails.
    public func save(to dataFolder: URL) {
        try? FileManager.default.createDirectory(at: dataFolder, withIntermediateDirectories: true)
        if let data = try? JSONEncoder().encode(self) {
            try? data.write(to: AppState.url(in: dataFolder), options: .atomic)
        }
    }
}
