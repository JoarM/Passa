# Roadmap

The steps to reach v1.0, followed by a backlog of work planned for after v1.0. For product goals see [mission.md](mission.md), for the protocol see [protocol.md](protocol.md), and for the code structure see [architecture.md](architecture.md).

Milestones are listed in dependency order. Milestones 1–4 build Rust crates that don't depend on each other much and can partly run in parallel. The four platform apps (milestones 7–10) can also be built in parallel once milestone 6 is done.

---

## v1.0

### Milestone 0: Foundations

Set up the repository so every later step is built, tested and checked automatically.

- [x] **Create the Rust workspace** with the 9 crates from architecture.md §3. Rust toolchain pinned to 1.100.0.
- [x] **Add a `buf.yaml` config** with `STANDARD` lint rules and `FILE` breaking-change rules. `buf lint` passes.
- [x] **Decide how to handle `FILE_ERROR_NONE`.** Renamed to `FILE_ERROR_UNSPECIFIED`, which means success, so the schema follows buf's default lint rules.
- [x] **Initialize the git repository** and make the first commit, including `Cargo.lock`. Default branch `master`, remote `github.com/JoarM/Ferry`.
- [x] **Choose a license:** `MIT OR Apache-2.0`, with `LICENSE-MIT` and `LICENSE-APACHE` files.
- [x] **Set up CI** with GitHub Actions ([`.github/workflows/ci.yml`](.github/workflows/ci.yml)) on Windows, macOS and Linux runners: `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test`.
- [x] **Run `buf lint`, `buf format` and `buf breaking` in CI.** On pull requests, the breaking-change check compares against the base branch and enforces the rules in protocol.md §10.
- [x] **Check dependencies in CI** with `cargo deny` ([`deny.toml`](deny.toml)): licenses, security advisories, duplicate versions and sources. UniFFI's MPL-2.0 license is allowed only for the UniFFI crates. One advisory is ignored: `basic-toml` is unmaintained, but it only comes in through the binding generator. Revisit it on the next UniFFI upgrade.
- [x] **Push and confirm the first CI run passes on GitHub.** Passed on commit `8d6f3a1`.
- [x] **Normalize line endings** with [`.gitattributes`](.gitattributes): LF everywhere, CRLF only for Windows scripts and `.sln` files.

**Done when:** every push is built, linted and tested on all three desktop operating systems.

### Milestone 1: Protocol logic (`passa-protocol`)

All protocol rules that can be checked without a network (architecture.md §3.2).

- [x] Length-prefixed framing for `Envelope` and `FileHeader`, with the 16 MiB limit (protocol.md §5).
- [x] Offer validation: unique IDs, totals, and the path rules in §8.1. Added a rule: no entry may be inside a path declared as a file.
- [x] `SenderSession` and `ReceiverSession` state machines covering Hello, Offer, accept/decline, file results, completion, cancellation, verification codes and every timeout (§6, §7.3).
- [x] Verification code calculation (§7.3), with test vectors checked against an independent SHA-256 implementation.
- [x] Property tests (`proptest`) for framing, paths, offers and the state machines.
- [x] `cargo-fuzz` targets for envelope decoding, path validation, offer validation and the receiver session, run for 60 s each in CI.
- [x] Spec gaps found while implementing are now in protocol.md: the Offer and OfferResponse timeouts, the receiver lingering before it closes, ignoring unknown message types after Hello, cancelling before the Offer, failure handling in §6.4, and the trust exchange steps in §7.3.
- [x] Confirm the fuzz job passes on GitHub. Passed on commit `8cb6be8`, after fixing the job to build for the glibc target instead of musl.

**Done when:** every transition and error case in protocol.md §6 has a test.

### Milestone 2: Identity and storage

- [x] `passa-identity`: Ed25519 key generation, self-signed certificate, fingerprint and its display formats (§2), and the `SecretStore` interface. Uses `ring` + `rcgen`; the key is stored as its 32-byte seed. Includes `MemorySecretStore` for tests and `FileSecretStore` (not secure) for `passa-cli`.
- [x] `passa-storage`: the `StorageProvider` interface and `FsStorage` (architecture.md §3.4, §5.1): `.passapart` temporary files, atomic rename, ` (1)` names on conflict, fixing names Windows can't store, walking folders when sending, and free-space checks. The interface gained `create_directory` and `end_transfer`. Committing uses a hard link so it never replaces a file, with a check-and-rename fallback on FAT/exFAT.
- [x] Tests for both on a temporary folder, including Windows-specific names and paths. The Windows name rules are tested on every OS; symlink, permission and non-Unicode tests run on macOS/Linux CI only.
- [x] Confirm the new tests pass on GitHub (macOS and Linux run tests that can't run on Windows). Passed on commit `2e33ccf`.

**Done when:** a device has a lasting identity, and received files are written safely with no partial files left behind.

### Milestone 3: Transport (`passa-transport`)

- [x] `quinn` endpoint with mutual TLS 1.3 that accepts only Ed25519 certificates and passes the peer's fingerprint to the application (§2.3, §4.1). One dual-stack UDP socket both listens and connects; `ring` is the only crypto backend.
- [x] Connection driver that runs the `passa-protocol` sessions over the control stream. Sessions gained `malformed_message` for frames that can't be decoded.
- [x] File streams with BLAKE3 hashing and at most 4 files sent at once (§6.4). The sender reports `SOURCE_CHANGED` if a file's size or modification time changes while it's read.
- [x] Trying all of a device's addresses in parallel ("happy eyeballs"), the 5 s handshake timeout and the "UDP may be blocked" error (§4.2).
- [x] Integration tests that run two endpoints over loopback: files and folders, more files than streams, decline, cancelling from either side, a missing or changed source, a write failure, verification codes, identity mismatch, an unreachable address, happy eyeballs and dual-stack listening.
- [x] Confirm the loopback tests pass on GitHub on all three OSes. Passed on commit `df295f2`.

**Done when:** two endpoints in one process can transfer files with verified hashes, and cancelling works from either side.

### Milestone 4: Discovery (`passa-discovery`)

- [x] mDNS advertising and browsing of `_passa._udp` (§3.1), using `mdns-sd`. Instance names include the short fingerprint so equal device names don't clash.
- [x] UDP multicast/broadcast fallback (§3.2). Replies to `reply_requested` are rate-limited per device instead of only going to new devices, so a device that restarts is found again at once (protocol.md updated).
- [x] External source for peers reported by the platform (for iOS).
- [x] Peer table that merges sources by device ID and expires stale devices.
- [x] Creating and parsing the `passa://` pairing URI used in QR codes, and manual address entry (§3.3), including host names resolved by the system.
- [x] Tests: unit tests for the sans-IO parts, UDP discovery between two instances over loopback, and real mDNS and multicast tests. The real-network tests pass on Windows; CI runs them for information only, because CI machines may not support multicast.
- [x] Confirm the tests pass on GitHub. Passed on commit `db3e3a0`, after fixing a race on Linux where a `Cancel` sent just before closing was reported as a lost connection. The informational real mDNS and multicast tests also passed on all three OSes.

**Done when:** devices on the same network find each other through mDNS, and through the UDP fallback when mDNS is blocked.

### Milestone 5: Engine and CLI

- [x] `passa-core` engine (architecture.md §3.7): tokio runtime, engine task, device list, transfer registry and the command/event API.
- [x] Trust store and settings (JSON, written atomically). Trusted devices' offers are accepted automatically; unknown devices' offers prompt the user; blocked devices are declined (§7.2).
- [x] Marking a device as trusted during a transfer, with verification codes (§7.3), and trusting through a QR code.
- [x] Rate limits and the one-prompt-per-sender rule (§11).
- [x] Check before connecting that an offer encodes to at most 16 MiB (§5.1), and tell the user to send fewer files (`TransferError::OfferTooLarge`).
- [x] Delete `.passapart` files left behind by a crash or power loss: record open temporary files in the data folder and remove them on the next start (mission: no partial files left behind).
- [x] Integration tests with two engines in one process: accept, decline, verified trust and auto-accept (also after a restart), blocking, one prompt per sender and the rate limit, receiving turned off, cancelling during the prompt, QR pairing, saved device name, and a full disk.
- [x] Confirm part 1 passes on GitHub. Passed on commit `545a869`.
- [x] `passa-cli` with `listen`, `send` and `devices` commands, plus `info`, `trusted`, `untrust` and `block`. `listen` asks before each offer and can compare verification codes (`v`). Tested end to end by running two `passa-cli` processes, including the verification flow.
- [x] Confirm part 2 passes on GitHub. Passed on commit `02f4787`.
- [ ] **Cross-machine test:** transfer large files and folders between Windows and macOS using `passa-cli`, over Wi-Fi and Ethernet. Steps and tables to fill in: [docs/cross-machine-test.md](docs/cross-machine-test.md). **Deferred:** no Mac available yet (2026-11-14). On the list of tests to run before release, [docs/release-tests.md](docs/release-tests.md).

**Done when:** two `passa-cli` nodes on different machines and operating systems find each other and transfer files with the full trust flow, using no platform UI.

### Milestone 6: Bindings (`passa-ffi`)

Before starting:

- [x] **Choose the product name: Passa.** It replaced the placeholder "Ferry" everywhere it appeared, including in the wire protocol:
  - mDNS service type `_passa._udp` (protocol.md §3.1). No service named `passa` is registered with IANA.
  - UDP announcement magic `PSA1` (§3.2)
  - QR code URI scheme `passa://` (§3.3)
  - ALPN `passa/1` (§4.1)
  - Temporary file extension `.passapart` (§6.4)
  - Verification code domain string `"passa-sas-v1"` (§7.3). The test vectors were recomputed and checked with .NET's SHA-256.
  - Certificate CN `passa-device` (§2.1)
  - Protobuf package `passa.v1` and the `proto/passa/` folder
  - Crate names `passa-*`

  The GitHub repository is still `JoarM/Ferry`; renaming it is optional, since GitHub redirects the old URL.

Then, in three parts:

**Part 1: the Rust FFI surface**

- [x] The full FFI API from architecture.md §4: `PassaCore` (with `new` for the built-in storage and `with_storage` for a platform one), commands, `SendItem`, events, and the `EventListener`, `StorageProvider` and `SecretStore` interfaces. IDs cross the FFI as strings. Tested in Rust through the FFI types and interfaces (`crates/passa-ffi/tests/ffi.rs`), including sending `Handle` items and receiving through a platform `StorageProvider`. UniFFI's Kotlin, Swift and Python generators accept the API.
- [x] Open `FileHandle::Fd` (Android) as a Rust `File`: `FileHandle::open_read`/`open_write` in `passa-storage`, the workspace's only `unsafe` block, with the soundness argument next to it. `FileHandle` is no longer `Clone`, so a descriptor can't be opened (and closed) twice. Tested on Unix in CI.
- [x] Open `SendItem::Handle` sources when each file's turn comes, not all at once when the offer is built. The driver opens each source on the blocking pool and calls `release_source` exactly once after each successful `open_source`, even if the transfer is aborted mid-file.
- [x] Confirm which UniFFI features `uniffi-bindgen-cs` supports (from its changelog; it has no feature matrix): foreign traits, enums with data, error enums with fields and async are supported. Unconfirmed: error types as record or enum fields, and `Option<Arc<dyn Trait>>` arguments. The API avoids both (`Event::Error` carries an `ErrorKind` and a message; two constructors instead of an optional storage argument).
- [x] Confirm part 1 passes on GitHub. Passed on commit `ea01733`.

**Part 2: C# (Windows)**

- [x] Build script `scripts/build-windows.ps1`: builds `passa_ffi.dll` and `passa-cli`, checks that `uniffi-bindgen-cs` is exactly `v0.12.0+v0.32.0`, and generates the C# bindings into `platforms/windows/Passa.Core/generated/` (not committed). Settings in `crates/passa-ffi/uniffi.toml`: public API in the `Passa.Core` namespace. `Passa.Core.csproj` copies the native library next to whatever references it, and refuses to build until the script has run.
- [x] Target .NET 10, the current LTS release. (.NET 8, the generator's documented minimum, went out of support on 2026-11-10.)
- [x] xUnit tests (`platforms/windows/Passa.Core.Tests`) that load the library and transfer files with a `passa-cli` process as the other device, in both directions, plus C# implementations of `EventListener`, `SecretStore` and `StorageProvider`, and exceptions crossing the boundary both ways.
- [x] Generator limit found: an enum variant's field can't share a name with another variant of the same enum. `FileFinished.error` became `failure`, and `Completed { succeeded, failed }` became `files_succeeded`/`files_failed` (architecture.md §4).
- [x] Build and test the C# bindings in CI (Windows).
- [x] Confirm part 2 passes on GitHub. Passed on commit `2fdbe59`.

**Part 3: Swift and Kotlin**

- [x] Kotlin: `scripts/build-android.sh` builds `libpassa_ffi.so` for arm64-v8a, armeabi-v7a and x86_64 with `cargo-ndk` (API 26), a host build of the library and `passa-cli`, and generates the Kotlin bindings (package `app.passa.core`, a placeholder until there's a domain). `platforms/android` is a Gradle project (wrapper 8.14.3 with a pinned checksum, AGP 8.13, Kotlin 2.2) whose `:core` library module packages the bindings, the `.so` files, JNA and R8 keep rules into an AAR. Minimum Android 8.0 (API 26).
- [x] JUnit tests (`platforms/android/core/src/test`) run on the JVM against the host build of the library, so they need no emulator: the same seven cases as the C# tests. Passing on Windows locally; the arm64 cross-build and the AAR also build locally.
- [x] Swift: `scripts/build-apple.sh` builds static libraries for macOS (arm64 + x86_64), iOS and the iOS simulator (arm64 + x86_64), combines them into `PassaFFI.xcframework` with the C header and module map, and generates the Swift bindings. `platforms/apple/PassaCore` is a Swift package (`PassaFFI` binary target plus the `PassaCore` target). Minimum macOS 13 and iOS 16.
- [x] XCTest tests (`platforms/apple/PassaCore/Tests`): the same seven cases, run with `swift test` on macOS. Not run locally (no Mac): CI is their first run.
- [x] The FFI type `FileHandle` is now `PlatformFile`, because `FileHandle` clashes with Foundation's in Swift and can't be qualified (the `PassaCore` module also has a `PassaCore` class).
- [x] Build and test the bindings in CI: Kotlin on Linux (all three ABIs, unit tests and the AAR), Swift on macOS (the full XCFramework and `swift test`).
- [x] Confirm part 3 passes on GitHub. Passed on commit `62068b4`, including the first run of the Swift tests on macOS.

**Decisions to confirm later.** Part 3 needed values the docs hadn't decided, so these are defaults. Each is repeated in the app milestone where it must be settled.

- **Minimum OS versions:** Android 10 (API 29, decided in Milestone 9; was API 26), macOS 13, iOS 16. Lower versions mean more users but less platform support (e.g. the Android pending-download flag needs API 29; a lower minSdk needs another way to hide incomplete files). Set in `scripts/build-android.sh` (`MIN_SDK`) and `platforms/android/core/build.gradle.kts` (`minSdk`); `scripts/build-apple.sh` (deployment targets) and `platforms/apple/PassaCore/Package.swift` (`platforms`). Each pair must match.
- **Package and bundle IDs:** the Kotlin package and Android namespace are `app.passa.core`, a placeholder until the project has a domain. The Android application ID and the Apple bundle IDs (Milestones 8–10) should use the same prefix, and they can't change after the first store release. Set in `crates/passa-ffi/uniffi.toml` (`package_name`), the Gradle `namespace`, and the test source folder `platforms/android/core/src/test/kotlin/app/passa/core`.

**UniFFI version:** `uniffi-bindgen-cs` lags behind new UniFFI releases, so the workspace pins `uniffi` to a version it supports (architecture.md §9).

- [x] Pin the exact `uniffi` version (`=0.32.0`) in the workspace `Cargo.toml`, with a comment explaining why.
- Before any future UniFFI upgrade, check that a compatible `uniffi-bindgen-cs` release exists, and run the binding tests on all platforms. If `uniffi-bindgen-cs` stops being maintained, the fallback is csbindgen with a hand-written C interface for Windows only.

**Done when:** each platform can load the library and transfer a file through generated bindings.

**Status:** met for Windows (C#) and macOS (Swift). The Kotlin bindings are tested on a desktop JVM, and the Android and iOS libraries are built in CI but haven't run on a device or emulator yet. The first run on Android is the start of Milestone 9, and on iOS the start of Milestone 10.

### Milestones 7–10: Platform apps

Each app needs the same core features:

- Device list with names, device types and trust state.
- Sending files and folders, by picking files and by dragging and dropping where the platform supports it.
- The incoming offer prompt, showing the sender, short fingerprint, file count, size and first few file names.
- Progress, speed and the result for each transfer, with cancelling.
- Trusting, removing trust from and blocking devices, including comparing verification codes and pairing by QR code or manual address.
- Settings: device name, receive folder, turning receiving on or off.
- Clear errors for blocked UDP, a port that's already in use, and missing permissions.

Plus the platform work from architecture.md §6:

#### Milestone 7: Windows (WinUI 3 / C#)

Minimum Windows 10 version 2004 (build 19041), decided 2026-11-14; Windows 10 gets a plain background instead of Mica. Built with Windows App SDK 2.6 and .NET 10, self-contained (no runtime to install).

**Part 1: the app and core features**

- [x] `platforms/windows/Passa.Windows`: everything that isn't UI, unit tested in `Passa.Windows.Tests` (23 tests, including two loopback transfers through the view models): the DPAPI `SecretStore` (current user, extra entropy, atomic writes), `MainViewModel` fed by core events moved to the UI thread, the transfer wording from the design canvas board "Every way a transfer ends", and sizes formatted like `passa-cli`.
- [x] `platforms/windows/Passa.App`: the WinUI 3 app following the design canvas: device tiles (click to pick files, or drop files on one), transfers with progress and follow-ups, the no-devices state, the incoming offer prompt, verification codes (asking and answering), pairing by QR code and by address, firewall help, settings with trusted and blocked devices, and the receiving switch. Ember accent and rounder corners per branddesign.md.
- [x] Checked by hand against `passa-cli` peers on this PC: discovery, an offer, decline, the full trust flow (code shown on both sides, the offer comes back, then accepted), and settings.
- [x] The core now reports the receive folder in `ThisDevice` (and republishes it when it changes).
- [x] CI builds the app and runs its tests on Windows.
- [x] Confirm part 1 passes on GitHub. Passed on commit `51237a5`.

**Part 2: background and system integration**

- [x] Single instance (Windows App SDK `AppInstance`): a second launch hands its activation to the running Passa, which brings its window forward, and exits. Checked by launching twice.
- [x] Closing the window hides it to the tray (with a one-time notification explaining that), and Quit in the tray menu exits. The tray icon is plain Win32 (`TrayIcon.cs`, no dependency): left click opens Passa; the native menu has Open Passa, Send files…, Receiving (checked) and Quit Passa; the icon shows the three states from the design (on, off, transfer in progress) in light or dark to match the taskbar, and comes back if Explorer restarts.
- [x] Notifications while the window is hidden: offers with Accept, Decline and Trust… (Trust opens the prompt in the app), finished transfers that need attention or brought files in, and verification codes another device asks about. An offer's notification is withdrawn when it's answered elsewhere or its transfer ends; leftovers from an earlier run are cleared at startup. Offers that arrived while hidden are asked about when the window opens. Checked by hand, except pressing a notification's own buttons, which UI Automation can't reach.
- [x] Network change detection (`NetworkInformation.NetworkStatusChanged` → `network_changed`).
- [x] Detect a connected network set to Public (Network List Manager) and show a warning with "Open network settings" on the Send page; the firewall help names the network.
- [x] First run: the welcome screen from the design, which asks for a device name only when the PC's name looks generated, pre-filled with "*first name*'s PC" from the Windows account.
- [x] Device type from Windows' power platform role (desktop, laptop or tablet), and the window icon.
- [x] Placeholder icons (app, tray states) drawn from the mark by `scripts/make-windows-icons.ps1`, to be replaced by the designer's.
- [x] Confirm part 2 passes on GitHub. Passed on commit `bcd1322`.

**Part 3: Explorer and installer**

- [x] MSIX package (`Package.appxmanifest`): identity `app.passa.windows` (placeholder prefix), Windows 10 2004 and later, .NET and the Windows App SDK bundled (about 100 MB; trimming can come later), package images drawn by `scripts/make-windows-icons.ps1`.
- [x] Firewall rule in the package: inbound UDP for Passa.exe on private and domain networks. Public networks stay closed; the app explains how to change a network to Private.
- [x] "Send with Passa" in Explorer's right-click menu: an `IExplorerCommand` COM class served out of process by Passa itself (`ExplorerCommand.cs`; Explorer never loads .NET). It appears in Windows 11's main menu and in Windows 10's menu. If Passa isn't running, Explorer starts it hidden in the tray. Choosing it opens a compact device picker.
- [x] Notification activation registered in the package (Windows App SDK app notifications).
- [x] `scripts/package-windows.ps1` builds the release library and the package, then signs it with `signtool`; `scripts/new-dev-certificate.ps1` makes the self-signed development certificate (CN=Passa Development). CI builds and signs a package on every push, with a throwaway certificate, and keeps it as an artifact with the `.cer` to trust.
- [x] Install the package on a PC and check: it installs, the firewall rule appears, "Send with Passa" shows in Explorer (Windows 11 and 10) and opens the picker, notifications open the app. **Checked on Windows 11 (2026-11-15):** installs, the firewall rules appear (Domain and Private), "Send with Passa" works. Windows 10 and clicking a notification in the packaged app are on [docs/release-tests.md](docs/release-tests.md).
- [x] Settings fixes found while testing: the main panel is rounded on both top corners like the Send page, and the Receiving switch sits on the card's trailing edge (its On/Off text is a separate label, since the switch's own text area kept it off the edge).
- [x] Classic "Send to" submenu: a packaged app's writes to AppData are redirected, so a shortcut in the `SendTo` folder would be invisible to Explorer. **Dropped (decided 2026-11-15):** "Send with Passa" already covers Windows 10 and 11.
- [x] Firewall profile: **domain and private networks (decided 2026-11-15)**, since office PCs are usually on domain networks. Public networks stay closed.
- [x] Confirm part 3 passes on GitHub. Passed on commit `4a0d578`, including the first run of the MSIX package job.

#### Milestone 8: macOS (SwiftUI)

Minimum macOS 13 Ventura, decided 2026-11-15. The bundle ID `app.passa.mac` uses the placeholder prefix until the project has a domain (Milestone 12).

**No Mac yet (2026-11-15).** CI compiles the app and runs its logic tests on a macOS runner, but nobody can run it or look at it. Everything that needs a person and a Mac goes on [docs/release-tests.md](docs/release-tests.md).

**Part 1: the app and core features**

- [x] `PassaKit`, a Swift package with the app logic the macOS and iOS apps share: the model fed by the core's events, the wording for every way a transfer ends, number formatting, and the Keychain `SecretStore`. The same behaviour and words as the Windows app, tested in CI with two cores on loopback.
- [x] The Xcode project, described in `platforms/apple/project.yml` and generated with XcodeGen, so no `.xcodeproj` is hand-edited or committed. `scripts/build-macos-app.sh` builds the library, generates the project and builds the app.
- [x] App with the core features above, following the macOS boards on the design canvas: devices in a sidebar, the selected device with its transfers and a drop area, the offer sheet, verification codes, pairing by QR code or address, a Settings window, and the welcome screen.
- [x] Sandboxed, with only the entitlements Passa needs: network client and server, user-selected files, and Downloads.
- [x] `SecretStore` using the Keychain.
- [x] Receive folder saved as a security-scoped bookmark (sandbox).
- [x] Local Network permission flow: the welcome screen explains it before macOS asks, and the device list explains how to turn it on.
- [x] Placeholder app icon drawn by `scripts/make-apple-icons.ps1`.
- [x] CI builds the app and runs the `PassaKit` tests.
- [x] Confirm part 1 passes on GitHub. Passed on commit `8c29560`, after fixing settings changes that briefly showed the old values. The app compiled on the first try; nobody has run it yet (docs/release-tests.md).

**Part 2: menu bar and background**

- [ ] Menu bar item from the design: receiving on or off, running transfers and recent results, "Open Passa" and "Settings…".
- [ ] Keeps running in the menu bar when the window closes; optional start at login.
- [ ] Notifications for offers (Accept and Decline buttons) and finished transfers.
- [ ] The toss animation on a running transfer (design canvas: "macOS: sending"). Part 1 shows a plain progress card.

**Part 3: Share menu**

- [ ] Share menu extension that picks a device and hands the files to the Passa app (launching it if needed), which sends them and shows progress in the menu bar (architecture.md §6, "macOS share extension"). Choose how the extension reaches the app, e.g. an App Group plus a URL scheme or XPC, and how it keeps access to the shared files in the sandbox.
- [ ] A signed, notarized build to download needs an Apple Developer ID (Milestone 12). Until then, CI keeps an unsigned build as an artifact.

#### Milestone 9: Android (Kotlin / Compose)

Started 2026-11-15, before Milestone 8 parts 2 and 3: those wait until someone has run the macOS app on a Mac.

- [x] Minimum Android version: **API 29, Android 10 (decided 2026-11-15)**, so received files use MediaStore pending entries with no second storage path for Android 8 and 9.
- [x] Package and application ID: **keep the `app.passa` placeholder (decided 2026-11-15)**, like macOS, and settle it with the others before the first store release (Milestone 12). The app is `app.passa.android`.

Built on Windows with emulators; what needs a real phone is on [docs/release-tests.md](docs/release-tests.md).

**Part 1: the app and core features**

- [x] `app.passa.logic`, the app logic: the model fed by the core's events, the wording for every way a transfer ends and number formatting, ported from PassaKit with the same words. No Android in it, so it's tested on the JVM with two cores on loopback, like the Swift and C# tests.
- [x] App with the core features above, in Compose with Material 3, following the Android boards on the design canvas: the device list with transfers and the receiving switch, the offer sheet, verification codes, pairing by QR code (this phone's code, and scanning another's) or address, settings, trusted and blocked devices, the welcome screen, and "not on Wi-Fi". Ember theme in light and dark, no dynamic color (branddesign.md §7).
- [x] `StorageProvider` using SAF for sending (files, and folders walked by the app) and MediaStore Downloads with pending entries for receiving. A folder that exists already gets a number, like the built-in storage; pending files left by a crash are deleted at startup.
- [x] Received files go to **Downloads › Passa, with no setting to change it (decided 2026-11-15)**. Another folder would need SAF writes, which are slow and don't show in the Downloads app.
- [x] `SecretStore` using an Android Keystore-wrapped key (AES-GCM), in storage that's never backed up or moved to a new phone. If the Keystore key is lost, the identity starts over rather than failing at every launch.
- [x] Multicast lock while Passa is on screen; network changes rediscover.
- [x] Runtime permissions: "Nearby devices" and notifications on Android 13 and later, asked on the welcome screen. **No Location permission on older versions (decided 2026-11-15)**: mDNS doesn't need it, so the welcome board's note about Location doesn't apply. The camera is asked for only when scanning.
- [x] Adaptive launcher icon with a themed (monochrome) layer, drawn from the arc mark.
- [x] Run the binding tests on an Android emulator (Milestone 6 only ran them on a desktop JVM), as instrumented tests in CI, with the Keystore and MediaStore tests. Two cores send to each other on the device, since there's no passa-cli there. CI runs them on Android 10, the oldest supported version.
- [x] CI builds the APK and runs the app logic tests.
- [x] Fixed in the core, for every app: offer prompts and results counted folders as files ("4 files" for a folder of 3 photos). The core now tells apps about files only, in `OfferSummary.file_count`, `SendStarted`, `Completed` and `FileFinished`. The wire protocol is unchanged: its `total_count` and result counts still include folders. passa-cli says "3 files" instead of "5 items".
- [x] Confirm part 1 passes on GitHub. Passed on commit `02bd076`, including the first run of the device tests on an Android 10 emulator (after making room on the runner: the emulator's data partition didn't fit).

**Part 2: background**

- [x] Foreground service during transfers, holding the multicast lock and showing progress with Cancel (design canvas: "Android: notifications"). It's a `dataSync` service that runs only while files are sent or received, not while an offer waits for an answer. Several transfers share one notification with their combined progress.
- [x] Notifications for offers (Accept, Decline, Trust…) and finished transfers, only while Passa isn't on screen; offers still waiting when Passa leaves the screen move to the shade. Like Windows, a successful send gets no notification, and neither does anything the user declined or cancelled. A code another device asks to compare also gets one. The words are in `app.passa.logic.Notices`, tested on the JVM.
- [x] **Android only lets an app start a foreground service while it's on screen or just after the user acts on one of its notifications (decided 2026-11-16).** Accept from the notification starts it at once. Files a trusted device sends while Passa is in the background, accepted without asking, show the same notification without the service, and Android may pause Passa until it's opened. Receiving in the background with nothing on screen needs a service running all the time: see "Receive with Passa closed" in part 4.
- [x] Confirm part 2 passes on GitHub. Passed on commit `ab7f53e` (the Apple jobs needed a rerun: no macOS runner picked them up in time).

**Part 3: share target**

- [x] Share target (`ACTION_SEND`, `ACTION_SEND_MULTIPLE`): pick a device and send (design canvas: "Android: share target"). "Passa" in the Share menu opens Passa on the device chooser, which says what's shared ("3 images", with the size). Shared text and links have no file, so Passa says it sends files only.
- [x] Direct share shortcuts for the four devices sent to most, from any send, so one tap in the share sheet starts sending. Android badges them with Passa's icon. If the device isn't found within 5 seconds, the chooser opens and says so. A blocked device's shortcut goes.
- [x] Confirm part 3 passes on GitHub. Passed on commit `f3a6d5d`.

**Part 4: fixes from the first test on a phone (2026-11-17)**

Found by the Android ↔ Windows test (docs/android-windows-test.md) on an Android 17 phone and a Windows 11 laptop.

- [x] **Devices stayed listed for a while after Passa closed.** mDNS said goodbye, but the UDP sighting lasted until it expired (90 s). Announcements now have a `leaving` flag (protocol.md §3.2): a device that stops advertising sends one, and others drop it at once. Fixed in the core, for every app.
- [x] **Passa on a phone disappears from other devices as soon as it leaves the screen** (core `set_visible`, not saved). Android pauses Passa there, so it couldn't receive anyway; before, it stayed listed and offers to it failed.
- [x] **"Receive with Passa closed" (decided 2026-11-17), off by default, in Settings.** Receiving only while Passa was open was too short. With it on, a `connectedDevice` foreground service runs all the time, showing a silent "Ready to receive" notification (its own channel, so it can be hidden) with Turn off. Like the transfer service, it can only start while Passa is on screen: switching it on, or opening Passa after Android stopped it. It doesn't start after the phone restarts until Passa is opened.
- [x] **The QR scanner's camera covered the text above it**, and had no rounded corners or scan frame. CameraX's default SurfaceView draws outside Compose's clipping; the preview is now a TextureView in a rounded box with the design's Ember corner brackets.
- [x] **Animations:** screens slide and fade (Material's shared axis); transfer cards and devices animate in, out and when they move; progress bars glide. With "Remove animations" on, screens just change.
- [x] **Time left changed every second**, which made it hard to read. It now changes at most every 5 s, and between 10 s and a minute it's rounded to 5 s ("About 25 s left"). All apps.
- [x] **A folder sent from Windows looked like loose files.** The folders were saved (Download/Passa/Album/2024/…), but "Open Downloads" opened the Downloads view, which on many phones lists every download in one flat list. "Open folder" (and Open on the notification) now opens Downloads › Passa in the Files app as a folder, and falls back to the Downloads view.
- [x] **Swiping Passa away in the recent apps screen left it listed** (found retesting part 4, 2026-11-18). There Passa stays started, even resumed, so it never hid, and the swipe kills it without warning. It now hides as soon as it stops being the top app (`onTopResumedActivityChanged`), which comes first, and shows again when it's back on top. The catch: in split screen it's hidden while the other app has focus. With "Receive with Passa closed" on, the service keeps it running after the swipe, so it stays listed and can receive, as intended. Force stop (App info) and a phone that kills Passa outright can't say goodbye: then it's dropped when its announcements expire (90 s).
- [x] Fixed in passa-cli: sending to an address could go to another device found at the same moment. It now waits for the device at that address.
- [x] Confirm part 4 passes on GitHub (`1d4cb1d`).
- [ ] Confirm the recent apps fix passes on GitHub.

#### Milestone 10: iOS (SwiftUI)

- [ ] Run the binding tests on the iOS simulator (Milestone 6 only built the iOS libraries), with `xcodebuild test` in CI.
- [ ] Confirm the minimum iOS version (iOS 16 for now) and use the bundle ID prefix chosen in Milestone 8 (Milestone 6, "Decisions to confirm later").
- [ ] App with the core features above. Receives only while in the foreground.
- [ ] `StorageProvider` using security-scoped URLs for sending and the Documents folder for receiving (visible in the Files app).
- [ ] `SecretStore` using the Keychain, with a shared access group.
- [ ] Bonjour discovery with `NWListener`/`NWBrowser`, reported to the core.
- [ ] Local Network permission and the Bonjour service in `Info.plist`.
- [ ] Share extension with its own send-only core, sharing the identity and trust store through an App Group.

**Done when (each app):** a user can send and receive files with every other platform.

### Milestone 11: Hardening

- [ ] **Check the estimated numbers through testing.** These were set without measurements and should be tested on real devices and networks:

  | Value | Current | Section |
  |---|---|---|
  | QUIC port | `47470/udp` | §4.1 |
  | Multicast group / port | `239.255.70.70:47471` | §3.2 |
  | Announcement interval / expiry | 30 s / 90 s | §3.2 |
  | QUIC idle timeout / keep-alive | 30 s / 10 s | §4.1 |
  | QUIC handshake timeout | 5 s | §4.2 |
  | Hello timeout | 10 s | §6.1 |
  | Offer timeout (after Hello) | 10 s | §6.2 |
  | User prompt timeout | 120 s | §6.3 |
  | OfferResponse timeout | 130 s | §6.3 |
  | Receiver linger before closing | 10 s | §6.5 |
  | Concurrent file streams | 4 | §6.4 |
  | Max control message size | 16 MiB | §5.1 |
  | Max file header size (local limit) | 64 KiB | §5.2 |
  | QUIC flow-control windows (stream / connection / send) | 8 MiB / 32 MiB / 32 MiB | architecture.md §3.5 |
  | File read and write chunk size | 256 KiB | architecture.md §3.5 |
  | Wait for queued control messages before closing | 1 s | architecture.md §3.5 |
  | Rate limit for unknown senders | 3 offers/min | §11 |

  Also check that the port and multicast group aren't already used by other common software.
- [ ] **Performance:** reach at least 80% of the available network speed on Wi-Fi and gigabit Ethernet (mission.md success criteria), with multi-GB files and with thousands of small files.
- [ ] **Network test matrix:** home routers, mesh Wi-Fi, guest networks, networks that block multicast, IPv6-only, and VPNs turned on.
- [ ] **Reliability:** interrupted transfers (Wi-Fi drop, sleep, app closed) fail cleanly and leave no partial files.
- [ ] **Security review** of the TLS verifier, trust flow, path validation and rate limits, plus a long fuzzing run.
- [x] **Make blocking invisible to the sender** (decided 2026-11-14). Done 2026-11-16: a blocked sender gets `DECLINE_REASON_USER` after 2 to 6 seconds, decided before free space is checked; `DECLINE_REASON_BLOCKED` stays in the schema but is never sent. The engine test checks the sender sees an ordinary decline. Today the engine declines offers from a blocked device with `DECLINE_REASON_BLOCKED` (`crates/passa-core/src/engine.rs`), so the sender's core learns it's blocked, and an instant reply would give it away too. Instead, answer with `DECLINE_REASON_USER` after a short random delay (a few seconds, like a person declining), and keep `Blocked` only in the receiver's own records. Update protocol.md §7 (the trust table) and §11 to match, and test that a blocked sender's outcome looks the same as an ordinary decline.
- [ ] **Usability test:** new users send their first file without instructions in under 10 seconds (mission.md).

**Done when:** every success criterion in mission.md is met on all four platforms.

### Milestone 12: Release

- [ ] Code signing and notarization: Windows certificate, Apple Developer ID, Android signing key.
  - Apple: an Apple Developer ID for signing and notarizing the macOS app, and the final bundle ID prefix (the placeholder is `app.passa`; IDs can't change after the first store release).
  - Windows: buy a code-signing certificate and replace the self-signed "CN=Passa Development" one. The Publisher in `platforms/windows/Passa.App/Package.appxmanifest` must match its subject, and CI signs with it from a secret instead of `scripts/new-dev-certificate.ps1`. (A Microsoft Store release is signed by the Store instead.)
- [ ] Run every test on [docs/release-tests.md](docs/release-tests.md): checks that need real devices and couldn't be done during development.
- [ ] Store listings: Microsoft Store, Mac App Store (or notarized direct download), Google Play, App Store.
- [ ] Privacy policy (no data leaves the local network) and the App Store privacy labels.
- [ ] Website or project page with downloads.
- [ ] Publish protocol.md as a stable v1.0 spec.

**Done when:** v1.0 is available on Windows, macOS, Android and iOS.

---

## Backlog (after v1.0)

Not required for v1.0. Listed roughly in order of expected value.

### Features

- **Linux app.** The Rust core already runs on Linux, so this needs a UI (e.g. GTK 4 or Qt) and packaging (Flatpak). Listed as a non-goal for v1 in mission.md.
- **Resuming interrupted transfers.** `FileHeader.offset` already exists. A `"resume"` capability would let the receiver report how many bytes it already has (protocol.md §12).
- **Trusting a device outside a transfer.** In v1.0, verification codes (§7.3) are only compared during a transfer, over its control stream. Users should also be able to trust a device from the device list without sending anything. Likely approach: a connection that sends only `Hello` followed by `TrustRequest` / `TrustConfirm`, with no `Offer`. This means relaxing the rule in §6.2 that each connection carries exactly one `Offer`. Also decide whether trusting a device should offer to set up trust in the other direction too.
- **Accepting part of an offer**, so the receiver can pick which files to receive. `OfferResponse` field 4 (`accepted_entry_ids`) is already reserved (protocol.md §12).
- **Sending text and links.** Out of scope for v1 (mission.md non-goals).
- **Browser fallback** for devices without the app, through a local web page opened from a QR code (mission.md non-goals).
- **Receiving in the background on iOS**, if the platform allows a reasonable way to do it.

### Protocol and networking

- **TCP + TLS fallback** for networks that block UDP. The protocol already avoids QUIC-specific features to allow this (protocol.md §4.2).
- **UDP fallback discovery on iOS**, which would need Apple's multicast networking entitlement.
- **Register the QUIC port with IANA** once the product name is final.
