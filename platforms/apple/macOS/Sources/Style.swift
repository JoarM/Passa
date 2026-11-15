import AppKit
import PassaCore
import PassaKit
import SwiftUI

/// Brand pieces (branddesign.md): the arc mark and device icons. The accent
/// color is Ember, from the asset catalog's AccentColor.
enum Style {
    /// The tint behind device icons.
    static let deviceTint = Color.accentColor.opacity(0.16)
    static let trusted = Color(red: 0x5C / 255, green: 0xC4 / 255, blue: 0x95 / 255)

    static func deviceSymbol(_ type: DeviceType) -> String {
        switch type {
        case .desktop: return "desktopcomputer"
        case .laptop: return "laptopcomputer"
        case .phone: return "iphone"
        case .tablet: return "ipad"
        default: return "display"
        }
    }

    static func severitySymbol(_ severity: Severity, _ direction: Direction) -> (name: String, color: Color) {
        switch severity {
        case .inProgress: return (direction == .sending ? "arrow.up.circle.fill" : "arrow.down.circle.fill", .accentColor)
        case .done: return ("checkmark.circle.fill", trusted)
        case .neutral: return ("minus.circle.fill", .secondary)
        case .needsALook: return ("exclamationmark.triangle.fill", .orange)
        case .failed: return ("xmark.octagon.fill", .red)
        }
    }

    /// System Settings › Privacy & Security › Local Network.
    static func openLocalNetworkSettings() {
        if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_LocalNetwork") {
            NSWorkspace.shared.open(url)
        }
    }
}

/// Filled Ember buttons for primary actions. macOS's own filled buttons put
/// white labels on the accent, which is too faint on Ember Light in dark
/// mode; the brand uses Ink labels there (branddesign.md §7).
struct PrimaryButtonStyle: ButtonStyle {
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.isEnabled) private var isEnabled
    var large = false

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(large ? .body.weight(.semibold) : .body.weight(.medium))
            .foregroundStyle(colorScheme == .dark ? Color("Ink") : Color.white)
            .padding(.horizontal, large ? 20 : 12)
            .padding(.vertical, large ? 7 : 4)
            .background(
                RoundedRectangle(cornerRadius: large ? 8 : 6)
                    .fill(Color.accentColor)
                    .opacity(isEnabled ? (configuration.isPressed ? 0.8 : 1) : 0.4)
            )
            .contentShape(Rectangle())
    }
}

extension ButtonStyle where Self == PrimaryButtonStyle {
    static var primary: PrimaryButtonStyle { PrimaryButtonStyle() }
    static var primaryLarge: PrimaryButtonStyle { PrimaryButtonStyle(large: true) }
}

/// The arc mark: a file tossed from one device to another (branddesign.md §5).
struct PassaMark: View {
    var color: Color = .accentColor

    var body: some View {
        Canvas { context, size in
            let s = min(size.width, size.height) / 100
            var arc = Path()
            arc.move(to: CGPoint(x: 16 * s, y: 78 * s))
            arc.addQuadCurve(to: CGPoint(x: 84 * s, y: 78 * s), control: CGPoint(x: 50 * s, y: -10 * s))
            context.stroke(arc, with: .color(color), style: StrokeStyle(lineWidth: 9 * s, lineCap: .round))
            for (x, y, r) in [(16.0, 78.0, 10.0), (84.0, 78.0, 10.0), (67.0, 45.0, 16.0)] {
                let circle = Path(ellipseIn: CGRect(x: (x - r) * s, y: (y - r) * s, width: 2 * r * s, height: 2 * r * s))
                context.fill(circle, with: .color(color))
            }
        }
        .aspectRatio(1, contentMode: .fit)
        .accessibilityHidden(true)
    }
}

/// A device's icon in a tinted circle.
struct DeviceIcon: View {
    let type: DeviceType
    var size: CGFloat = 36

    var body: some View {
        ZStack {
            Circle().fill(Style.deviceTint)
            Image(systemName: Style.deviceSymbol(type))
                .font(.system(size: size * 0.46))
                .foregroundStyle(Color.accentColor)
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}

/// Files and folders from a drop, as paths.
enum Drop {
    static func paths(from providers: [NSItemProvider], then deliver: @escaping ([String]) -> Void) -> Bool {
        let group = DispatchGroup()
        let lock = NSLock()
        var paths: [String] = []
        for provider in providers where provider.canLoadObject(ofClass: URL.self) {
            group.enter()
            _ = provider.loadObject(ofClass: URL.self) { url, _ in
                if let url, url.isFileURL {
                    lock.lock()
                    paths.append(url.path)
                    lock.unlock()
                }
                group.leave()
            }
        }
        group.notify(queue: .main) {
            if !paths.isEmpty {
                deliver(paths)
            }
        }
        return !providers.isEmpty
    }

    /// "Choose Files…": files and folders, several at once.
    static func choose(sendingTo name: String) -> [String] {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = true
        panel.allowsMultipleSelection = true
        panel.prompt = "Send"
        panel.message = "Choose files or folders to send to \(name)."
        guard panel.runModal() == .OK else {
            return []
        }
        return panel.urls.map(\.path)
    }
}
