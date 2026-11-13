# Mission

**Make sending a file to another device on the same network as easy as handing it to someone across the room.**

No accounts, no cloud, no cables, no setup. Open the app on two devices, pick a file, pick a device, done.

## The problem

Moving a file between your own devices on the same Wi-Fi is still awkward:

- **Cloud services** (Drive, Dropbox, email-to-self) send local files out to the internet and back, which is slow and needs an account.
- **Platform-specific tools** (AirDrop, Nearby Share, Quick Share) only work inside one ecosystem.
- **USB drives and cables** need hardware you may not have with you.
- **Network shares (SMB, FTP)** are hard to set up and confusing for non-technical users.

## Who it's for

- People with devices on more than one platform (e.g. a Windows PC, an Android phone and a MacBook).
- Households and small offices that share files between people on the same network.
- Anyone who wants files to stay on their local network.

## Core principles

1. **Zero configuration.** Devices find each other automatically. No IP addresses, ports or pairing codes in the normal flow.
2. **Local only.** Files go directly between devices over the LAN. Nothing passes through or is stored on an external server.
3. **Cross-platform.** Works the same on Windows, macOS, Android and iOS, with Linux to follow.
4. **Secure by default.** Transfers are encrypted, and the receiver must accept an incoming file unless they have chosen to trust the sender.
5. **Fast.** Use the full speed of the local network and handle large files (multi-GB) and many files at once.
6. **Simple.** A first-time user should be able to send a file in under 10 seconds without instructions.

## Goals (v1)

- Automatically find other devices running the app on the local network.
- Send one or more files, or a folder, to a chosen device.
- Accept or decline incoming transfers, with a clear prompt (sender name, file names, total size).
- Show progress, speed and success or failure for each transfer.
- Encrypt transfers end to end.
- Let users set a friendly device name.
- Save received files to a configurable folder.

## Non-goals (for now)

- Transfers over the internet or between different networks.
- User accounts, cloud sync or file storage.
- Continuous folder syncing (this app sends files; it doesn't sync them).
- Chat or messaging beyond what a transfer needs.
- Sending text, links or clipboard contents.
- A browser fallback for devices without the app.
- Linux (planned after v1).

## Success criteria

- Two devices on the same network find each other within a few seconds of opening the app.
- A file transfer reaches at least 80% of the available LAN throughput.
- Interrupted transfers fail cleanly, with no corrupt partial files left behind (stretch goal: resume them).
- A new user completes a first transfer without reading any documentation.

## Decisions

| Topic | Decision | Notes |
|---|---|---|
| **Architecture** | Shared Rust core with a native UI on each platform | The core handles discovery, protocol, encryption and transfers. Platform UIs call it through bindings (e.g. UniFFI). |
| **v1 platforms** | Windows, macOS, Android, iOS | Linux can come later, since the Rust core already runs there. macOS and iOS can share SwiftUI code. |
| **Discovery** | mDNS/DNS-SD first, then UDP multicast/broadcast, then manual IP entry or QR code | Covers networks that block multicast. See the iOS row for the exception. |
| **Browser fallback** | Not in v1 | App-to-app only. Could be revisited later for guest devices. |
| **Trust model** | Ask before each transfer, with optional trusted devices | Each device has a persistent key pair. Marking a device as trusted pins its key fingerprint, and transfers from it are accepted automatically. |
| **Content types** | Files and folders only | No text, link or clipboard sending in v1. |
| **Windows UI** | WinUI 3 with C# | Calls the Rust core through generated C# bindings (csbindgen or UniFFI's C# backend). |
| **Transport & encryption** | QUIC (`quinn`) with TLS 1.3 | Each device has a self-signed certificate, and its fingerprint is the device's identity. Several files can be sent at once over one connection. |
| **Protocol** | Our own versioned protocol | Runs over QUIC streams. Written spec, version agreed in the handshake, compact binary encoding. |
| **iOS** | Bonjour (`NWBrowser`) for discovery only | No multicast entitlement and no UDP broadcast fallback on iOS. Manual IP entry and QR code pairing still work. iOS receives files only while the app is open. |
| **Blocked UDP** | No TCP fallback in v1 | The protocol must not depend on QUIC-specific features, so a TCP + TLS 1.3 fallback can be added later without changing the protocol. Detect blocked UDP and show a clear error. |
| **Message encoding** | Protobuf (`prost`) | Gives a versioned schema. Only the Rust core reads protocol messages; the platform UIs talk to the core through bindings. |
| **iOS sending** | Share extension included in v1 | Users can send from any app's share sheet, which is the main way people send files on iOS. |

## Open questions

None right now. New questions will be added here as design and implementation continue.
