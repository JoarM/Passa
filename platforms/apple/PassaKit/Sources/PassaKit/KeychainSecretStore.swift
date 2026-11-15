import Foundation
import PassaCore
import Security

/// Keeps the device's private key in the Keychain (architecture.md §6).
///
/// Generic password items, one per key, under a service name. They're
/// available after the first unlock and never leave this device (no iCloud
/// Keychain sync): another device with the same key would be the same
/// device to everyone else.
public final class KeychainSecretStore: SecretStore, @unchecked Sendable {
    private let service: String

    /// - Parameter service: tests use their own, so they don't touch the app's key.
    public init(service: String = "app.passa.identity") {
        self.service = service
    }

    private func baseQuery(_ key: String) -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: key,
        ]
    }

    public func get(key: String) throws -> Data? {
        var query = baseQuery(key)
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        var result: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &result)
        if status == errSecItemNotFound {
            return nil
        }
        try check(status, "read")
        return result as? Data
    }

    public func set(key: String, value: Data) throws {
        let update: [String: Any] = [kSecValueData as String: value]
        let status = SecItemUpdate(baseQuery(key) as CFDictionary, update as CFDictionary)
        if status != errSecItemNotFound {
            return try check(status, "update")
        }
        var add = baseQuery(key)
        add[kSecValueData as String] = value
        add[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        add[kSecAttrLabel as String] = "Passa device key"
        try check(SecItemAdd(add as CFDictionary, nil), "save")
    }

    public func delete(key: String) throws {
        let status = SecItemDelete(baseQuery(key) as CFDictionary)
        if status != errSecItemNotFound {
            try check(status, "delete")
        }
    }

    /// The core expects the bindings' StorageError; anything else would be
    /// an unexpected error on the Rust side.
    private func check(_ status: OSStatus, _ action: String) throws {
        guard status == errSecSuccess else {
            let text = SecCopyErrorMessageString(status, nil) as String? ?? "error \(status)"
            throw StorageError.Io(detail: "couldn't \(action) the key in the Keychain: \(text)")
        }
    }
}
