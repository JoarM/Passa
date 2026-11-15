import AppKit
import Foundation
import Network
import PassaCore
import PassaKit

/// Owns the model and the Mac-specific pieces around it: the data folder,
/// the welcome screen's state, the receive folder's sandbox access and
/// network changes.
final class AppController: ObservableObject {
    @Published private(set) var model: AppModel?
    /// The core couldn't start (e.g. the Keychain refused): shown instead of the app.
    @Published private(set) var startupError: String?
    @Published private(set) var state: AppState

    private let dataFolder: URL
    /// The chosen receive folder, kept open for the sandbox while Passa runs.
    private var receiveFolderAccess: URL?
    private var networkMonitor: NWPathMonitor?

    init() {
        let support = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        dataFolder = support.appendingPathComponent("Passa", isDirectory: true)
        state = AppState.load(from: dataFolder)
        do {
            let config = CoreConfig(
                dataDir: dataFolder.path,
                defaultDeviceName: DeviceInfo.computerName(),
                deviceType: DeviceInfo.type(),
                os: "macos",
                appVersion: DeviceInfo.appVersion,
                discovery: .network,
                bindAddress: nil,
                port: nil,
                defaultReceiveFolder: DeviceInfo.defaultReceiveFolder()
            )
            let model = try AppModel(config: config, secrets: KeychainSecretStore())
            self.model = model
            restoreReceiveFolder(model)
            // Before the welcome screen is done, nothing touches the network,
            // so macOS asks about the local network only after Passa explains why.
            if state.firstRunDone {
                start(model)
            }
        } catch {
            startupError = Wording.message(error)
        }
    }

    /// "Continue" on the welcome screen.
    func finishFirstRun() {
        state.firstRunDone = true
        state.save(to: dataFolder)
        if let model {
            start(model)
        }
    }

    private func start(_ model: AppModel) {
        model.start()
        let monitor = NWPathMonitor()
        var first = true
        monitor.pathUpdateHandler = { [weak model] _ in
            DispatchQueue.main.async {
                // The first update is the network as it is now.
                if first {
                    first = false
                } else {
                    model?.networkChanged()
                }
            }
        }
        monitor.start(queue: DispatchQueue(label: "app.passa.network"))
        networkMonitor = monitor
    }

    // MARK: - Receive folder

    /// "Change…" in Settings: pick a folder, and keep access to it.
    func chooseReceiveFolder() {
        guard let model else {
            return
        }
        let panel = NSOpenPanel()
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.canCreateDirectories = true
        panel.allowsMultipleSelection = false
        panel.prompt = "Choose"
        panel.message = "Choose where Passa saves the files it receives."
        if let current = model.receiveFolder {
            panel.directoryURL = URL(fileURLWithPath: current)
        }
        guard panel.runModal() == .OK, let url = panel.url else {
            return
        }
        guard let bookmark = try? url.bookmarkData(options: .withSecurityScope, includingResourceValuesForKeys: nil, relativeTo: nil) else {
            model.lastError = "Passa couldn't keep access to that folder. Try another one."
            return
        }
        keepAccess(to: url)
        state.receiveFolderBookmark = bookmark
        state.save(to: dataFolder)
        model.setReceiveFolder(url.path)
    }

    /// Back to Downloads › Passa.
    func useDefaultReceiveFolder() {
        receiveFolderAccess?.stopAccessingSecurityScopedResource()
        receiveFolderAccess = nil
        state.receiveFolderBookmark = nil
        state.save(to: dataFolder)
        model?.setReceiveFolder(DeviceInfo.defaultReceiveFolder())
    }

    /// The sandbox forgets a chosen folder when Passa quits; the bookmark
    /// brings the access back.
    private func restoreReceiveFolder(_ model: AppModel) {
        guard let bookmark = state.receiveFolderBookmark else {
            return
        }
        var stale = false
        guard let url = try? URL(resolvingBookmarkData: bookmark, options: .withSecurityScope, relativeTo: nil,
                                 bookmarkDataIsStale: &stale) else {
            // The folder is gone: back to the default rather than failing every transfer.
            useDefaultReceiveFolder()
            return
        }
        keepAccess(to: url)
        if stale, let fresh = try? url.bookmarkData(options: .withSecurityScope, includingResourceValuesForKeys: nil, relativeTo: nil) {
            state.receiveFolderBookmark = fresh
            state.save(to: dataFolder)
        }
        if model.receiveFolder != url.path {
            model.setReceiveFolder(url.path)
        }
    }

    private func keepAccess(to url: URL) {
        receiveFolderAccess?.stopAccessingSecurityScopedResource()
        // False for URLs straight from the open panel, which are accessible anyway.
        _ = url.startAccessingSecurityScopedResource()
        receiveFolderAccess = url
    }
}
