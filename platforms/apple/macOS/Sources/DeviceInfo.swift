import Foundation
import IOKit.ps
import PassaCore
import SystemConfiguration

/// Facts about this Mac for the core and the screens.
enum DeviceInfo {
    /// The name from System Settings › General › Sharing, like "Anna's MacBook Air".
    static func computerName() -> String {
        if let name = SCDynamicStoreCopyComputerName(nil, nil) as String?, !name.isEmpty {
            return name
        }
        return Host.current().localizedName ?? "Mac"
    }

    /// A laptop has an internal battery.
    static func type() -> DeviceType {
        guard let info = IOPSCopyPowerSourcesInfo()?.takeRetainedValue(),
              let sources = IOPSCopyPowerSourcesList(info)?.takeRetainedValue() as? [CFTypeRef] else {
            return .desktop
        }
        for source in sources {
            if let description = IOPSGetPowerSourceDescription(info, source)?.takeUnretainedValue() as? [String: Any],
               description[kIOPSTypeKey] as? String == kIOPSInternalBatteryType {
                return .laptop
            }
        }
        return .desktop
    }

    /// The real home folder. In the sandbox, NSHomeDirectory() is the app's
    /// container instead.
    static func homeFolder() -> String {
        if let entry = getpwuid(getuid()), let dir = entry.pointee.pw_dir {
            return String(cString: dir)
        }
        return NSHomeDirectory()
    }

    /// Downloads/Passa, which the Downloads entitlement lets Passa write to.
    static func defaultReceiveFolder() -> String {
        homeFolder() + "/Downloads/Passa"
    }

    /// "Downloads › Passa" for a folder in the home folder, else the full path.
    static func displayPath(_ path: String) -> String {
        let home = homeFolder()
        guard path.hasPrefix(home + "/") else {
            return path
        }
        return path.dropFirst(home.count + 1).split(separator: "/").joined(separator: " › ")
    }

    /// Free space where `path` is (or would be), if known.
    static func freeSpace(at path: String) -> Int64? {
        var url = URL(fileURLWithPath: path)
        while !FileManager.default.fileExists(atPath: url.path) && url.pathComponents.count > 1 {
            url.deleteLastPathComponent()
        }
        let values = try? url.resourceValues(forKeys: [.volumeAvailableCapacityForImportantUsageKey])
        return values?.volumeAvailableCapacityForImportantUsage
    }

    static var appVersion: String {
        Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "0.0.0"
    }
}
