# Handover

Where Passa stands on 2026-11-15, for picking the work up on another device.
Delete or update this file once you're settled.

## The project in one paragraph

Passa (formerly Ferry; the GitHub repo is still `JoarM/Ferry`) sends files
between devices on the same local network, with no account and no internet.
A Rust core does discovery, transport, the protocol and storage; each platform
has a native app on top, through generated bindings (UniFFI). Read these first:

- [mission.md](mission.md): what Passa is for and what it won't do.
- [protocol.md](protocol.md): the wire protocol (QUIC, mDNS, trust and verification codes).
- [architecture.md](architecture.md): how the core and the apps fit together, and the repository layout (§7).
- [roadmap.md](roadmap.md): milestones, with what's done and what was decided along the way.
- [branddesign.md](branddesign.md): the brand and design brief (colors, shapes, wording, accessibility).
- [docs/release-tests.md](docs/release-tests.md): checks that need real devices, to run before release.

The design canvas with every screen (46 boards, all four platforms) is a
claude.ai artifact: https://claude.ai/artifact/C4uDnRT53k3q3QxcANnf9G

## Status

| Milestone | State |
|---|---|
| 0–6: foundations, protocol, identity, transport, discovery, engine and CLI, bindings | Done |
| 7: Windows app (WinUI 3) | Done: app, tray and background, MSIX package with "Send with Passa" in Explorer |
| 8: macOS app (SwiftUI) | Part 1 done and passing CI on `8c29560`. Parts 2 and 3 wait until the app has been run on a Mac |
| 9: Android app (Compose) | Part 1 done and passing CI on `02bd076`, run on emulators only. Part 2 (background) done and passing CI on `ab7f53e`. Part 3 (share target) done and passing CI on `f3a6d5d`. First real-phone test (Android 17 with Windows 11) on 2026-11-17; part 4 fixes what it found, passing CI on `1d4cb1d`; retested 2026-11-18, all good except swiping Passa away in recent apps (fixed, waiting for CI). Other real-phone checks to do |
| 10: iOS, 11: Hardening, 12: Release | Not started |

## Next up: after Milestone 9

Android came before the rest of Milestone 8 because this machine is Windows:
an Android app can be built, run and tested here, a Mac app can't. With part 3
(share target) its parts are all built; what's left needs a real phone
(docs/release-tests.md, Android). Milestones 8 and 10 need a Mac. Of Milestone
11, the security review, the fuzzing and making blocking invisible can be done
on Windows.

## Later: Milestone 8, part 2

From roadmap.md:

- Menu bar item from the design: receiving on or off, running transfers and
  recent results, "Open Passa" and "Settings…". The menu bar glyph is a
  template image with three states (branddesign.md, "Tray and menu bar states").
- Keep running in the menu bar when the window closes (today
  `AppDelegate.applicationShouldTerminateAfterLastWindowClosed` returns true
  in `platforms/apple/macOS/Sources/PassaApp.swift`); optional start at login.
- Notifications for offers (Accept and Decline buttons) and finished
  transfers. `AppModel` already has `onOfferArrived`, `onOfferClosed` and
  `onTransferEnded` hooks for this.
- The toss animation on a running transfer (design board "macOS: sending").

Then part 3: the Share menu extension, and how it hands files to the app.

## Where the code is

- `crates/`: the Rust core. `passa-ffi` is the binding surface; `passa-cli` is a
  command-line peer, handy as "the other device" in tests.
- `platforms/windows/`: `Passa.App` (WinUI), `Passa.Windows` (app logic,
  tested), `Passa.Core` (C# bindings).
- `platforms/apple/`:
  - `PassaCore/`: the Swift bindings package (generated, not committed).
  - `PassaKit/`: app logic shared by the macOS and iOS apps: `AppModel`,
    wording, formatting, Keychain secret store. Tested with two cores on loopback.
  - `macOS/`: the SwiftUI app. `project.yml` describes the Xcode project;
    XcodeGen generates `Passa.xcodeproj`, which isn't committed.
- `platforms/android/`: `:core` (Kotlin bindings) and `:app` (the Compose app;
  `app.passa.logic` is its app logic, `app.passa.platform` the Keystore,
  MediaStore and SAF pieces).
- `scripts/`: build scripts per platform, icon drawing, Windows packaging.

The macOS app's logic mirrors the Windows app's (`MainViewModel.cs`,
`Wording.cs`, `Format.cs`): the words must stay the same on every platform,
except where a platform really differs (on Apple, "Couldn't reach" points to
the Local Network setting, not a firewall).

## Building

**Windows** (PowerShell): `./scripts/build-windows.ps1`, then
`dotnet build platforms/windows/Passa.App -p:Platform=x64`. Tests:
`dotnet test platforms/windows/Passa.Core.Tests` and `Passa.Windows.Tests`.
Package: `./scripts/package-windows.ps1` (makes a throwaway self-signed
certificate; to install, trust its `passa-dev.cer` under Local Machine ›
Trusted People first).

**macOS** (needs Xcode, and `brew install xcodegen`):

```sh
scripts/build-apple.sh --platform macos      # core library and Swift bindings
(cd platforms/apple/PassaKit && swift test)  # app logic tests
scripts/build-macos-app.sh --skip-core       # Passa.app in target/xcode/Build/Products/Debug/
```

To work in Xcode: `cd platforms/apple && xcodegen`, then open `Passa.xcodeproj`.
Edit `project.yml` rather than the project, since it's regenerated.

**Android** (JDK 17, the Android SDK with NDK, `cargo install cargo-ndk`;
`JAVA_HOME` and `ANDROID_HOME` set). From Git Bash:

```sh
scripts/build-android.sh                     # libraries for all ABIs, Kotlin bindings
cd platforms/android
./gradlew :core:testDebugUnitTest :app:testDebugUnitTest   # JVM tests
./gradlew :app:installDebug                  # onto a running emulator or phone
./gradlew :core:connectedDebugAndroidTest :app:connectedDebugAndroidTest  # device tests
```

The Windows machine has emulators `passa-api36` and `passa-api29`
(`emulator -avd passa-api36`). An emulator sits behind its own network: it
reaches this PC's loopback as `10.0.2.2`, but the PC can't reach it. To send
*to* the app, build passa-cli for it (`cargo ndk -t x86_64 --platform 29 build
-p passa-cli`), `adb push` it to `/data/local/tmp`, and run it there against
`127.0.0.1:47470`. In Git Bash, set `MSYS_NO_PATHCONV=1` for adb paths.

**Rust**: `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`.

## If the new device is a Mac

Nobody has run the macOS app yet: there was no Mac while it was built, so CI
was the only compiler. That makes the macOS section of
[docs/release-tests.md](docs/release-tests.md) the first thing to do: build
it, run it, and compare it with the macOS boards on the design canvas (light
and dark). Fixing what turns up there may come before part 2.

A Mac also unblocks the **cross-machine test** (Windows ↔ macOS with
`passa-cli`, [docs/cross-machine-test.md](docs/cross-machine-test.md)) and the
Windows app ↔ macOS app test.

## Open decisions

- **Bundle and package ID prefix:** `app.passa` is a placeholder until the
  project has a domain. IDs can't change after the first store release
  (roadmap.md, Milestone 12).
- **Code signing:** a Windows code-signing certificate and an Apple Developer
  ID (Milestone 12). Until then Windows uses the self-signed "CN=Passa
  Development" certificate and the Mac build is signed to run locally only.

Decided recently: minimum Android 10, API 29 (2026-11-15); minimum macOS 13 (2026-11-15); the Windows firewall rule
covers domain and private networks; the classic Windows "Send to" submenu was
dropped in favour of "Send with Passa".

## How we've been working

- One milestone part at a time. Commit and push only when asked; CI results
  get reported back before the part is marked done in the roadmap.
- Everything that can't be checked without a device goes on
  docs/release-tests.md instead of being forgotten.
- CI (`.github/workflows/ci.yml`) runs Rust on three OSes, the bindings on
  each platform, the Windows app and package, the macOS app, buf, cargo-deny
  and short fuzz runs. The GitHub CLI (`gh run view <id> --log-failed`)
  fetches failure logs.
- On Windows: edit files with an editor or Git Bash tools, not PowerShell 5.1's
  `Get-Content`/`Set-Content`, which garble non-ASCII text such as "…" and "·".
