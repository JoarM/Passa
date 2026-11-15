import AppKit
import PassaKit
import SwiftUI

@main
struct PassaApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var delegate
    @StateObject private var controller = AppController()

    var body: some Scene {
        // One main window: Passa is one place, not documents.
        Window("Passa", id: "main") {
            RootView()
                .environmentObject(controller)
                .frame(minWidth: 680, minHeight: 460)
        }
        .defaultSize(width: 860, height: 620)
        .commands {
            CommandGroup(replacing: .newItem) {}
        }

        Settings {
            SettingsView()
                .environmentObject(controller)
        }
    }
}

final class AppDelegate: NSObject, NSApplicationDelegate {
    /// Until the menu bar item (Milestone 8, part 2), closing the window quits.
    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        true
    }
}

/// The welcome screen first, then the app.
struct RootView: View {
    @EnvironmentObject private var controller: AppController

    var body: some View {
        if let message = controller.startupError {
            StartupErrorView(message: message)
        } else if let model = controller.model {
            if controller.state.firstRunDone {
                MainView(model: model)
            } else {
                WelcomeView(model: model)
            }
        }
    }
}

struct StartupErrorView: View {
    let message: String

    var body: some View {
        VStack(spacing: 12) {
            Image(systemName: "exclamationmark.triangle")
                .font(.system(size: 32))
                .foregroundStyle(.secondary)
            Text("Passa couldn't start")
                .font(.title2.weight(.semibold))
            Text(message)
                .multilineTextAlignment(.center)
                .foregroundStyle(.secondary)
                .textSelection(.enabled)
            Button("Quit Passa") { NSApp.terminate(nil) }
        }
        .padding(40)
        .frame(maxWidth: 460)
    }
}
