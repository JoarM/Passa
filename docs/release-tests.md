# Tests to run before release

Checks that couldn't be done when the work was built, usually for lack of a
device. CI covers the logic and builds; these need real hardware, a real
network or a person looking at the screen. Each one says where it came from.
Run them all before Milestone 12 (Release), and tick them here with the date
and what was used.

## Across platforms

- [ ] **Cross-machine test** (Milestone 5): large files and folders between Windows and macOS with `passa-cli`, over Wi-Fi and Ethernet. Steps and tables: [cross-machine-test.md](cross-machine-test.md).
- [ ] **Windows app and macOS app together** (Milestones 7–8): each finds the other, files and folders go both ways, trust and verification codes work, and blocking one hides the other's offers without telling it.
- [ ] **Android app with the Windows and macOS apps** (Milestone 9): the same checks as above, on a real phone on the same Wi-Fi.

## Windows

- [ ] **Windows 10** (Milestone 7, part 3): the package installs, the firewall rule appears, "Send with Passa" shows in Explorer's menu and opens the picker, and the window has a plain background instead of Mica.
- [ ] **Clicking a notification in the installed package** (Milestone 7, part 3) opens Passa. Checked unpackaged only.
- [ ] **ARM64** (Milestone 7): the ARM64 package builds, installs and transfers files. Only x64 has been built and run.
- [ ] **Real certificate** (Milestone 12): once it's bought, the package installs without trusting `passa-dev.cer` first, and SmartScreen doesn't warn.

## macOS

No Mac was available while Milestone 8 was built. CI compiled the app and ran its logic tests, but nobody has seen it run.

- [ ] **It looks like the design** (Milestone 8): the main window, offer sheet, verification, pairing, settings and first run, in light and dark mode, against the macOS boards on the design canvas.
- [ ] **Local Network permission** (Milestone 8): the prompt appears after "Continue" on the welcome screen, with Passa's own text; after "Don't Allow", the device list explains how to turn it on. Check on macOS 15 or later, where the prompt is strictest.
- [ ] **Sandbox and receive folder** (Milestone 8): files land in Downloads › Passa; choosing another folder still works after quitting and reopening Passa.
- [ ] **Keychain** (Milestone 8): the device keeps its identity (same device code) after quitting and reopening, and after an update.
- [ ] **Drag and drop** (Milestone 8): files and folders dropped from Finder onto the drop area or onto a device in the sidebar are sent.
- [ ] **macOS 13** (Milestone 8): the minimum version runs the app. CI runs a newer macOS.
- [ ] **Intel Mac** (Milestone 8): the x86_64 build runs and transfers files. CI runs on Apple silicon.

## Android

[android-windows-test.md](android-windows-test.md) walks through most of these with the Windows app. Milestone 9 part 1 was built and run on emulators (Android 16, and Android 10 for the device tests). Files went both ways with `passa-cli`, but an emulator sits behind its own network, so discovery and the camera were never tried.

- [ ] **Discovery on Wi-Fi** (Milestone 9): a real phone finds the Windows app and passa-cli by itself and they find it, without typing an address. That checks the multicast lock and mDNS on a real Wi-Fi network.
- [ ] **Scanning a QR code** (Milestone 9): the phone scans the Windows app's code with the camera, pairs, and the device shows as trusted. After "Don't allow" for the camera, the scan screen explains how to allow it.
- [ ] **Not on Wi-Fi** (Milestone 9): with Wi-Fi off the home screen says so and "Open Wi-Fi settings" opens the Wi-Fi panel; turning Wi-Fi on finds devices again. With the phone's hotspot on, a laptop on the hotspot can send to it.
- [ ] **Sending a folder** (Milestone 9): a folder from the Files app and one from an SD card or USB drive arrive with their subfolders.
- [ ] **Keystore on real hardware** (Milestone 9): the identity (device code) survives closing Passa, restarting the phone and updating the app; clearing the app's data makes a new one.
- [ ] **Android 10** (Milestone 9): the minimum version installs, receives into Downloads › Passa and sends picked files. CI runs the device tests on an Android 10 emulator.
- [ ] **Samsung and other makers** (Milestone 9): received files show in the maker's own Files app under Download › Passa, and "Open folder" opens Download › Passa as a folder (or, if that phone's Files app can't, the Downloads view). A received folder keeps its subfolders.
- [ ] **Transfers in the background** (Milestone 9, part 2): a large transfer keeps going with the screen off and Passa in the background, on a phone with battery saving on, and on a Samsung or Xiaomi phone, whose makers stop background apps more eagerly. Passed on an Android 17 phone with the screen off (1–2 GB from Windows at 13.5 MB/s, 2026-11-17); battery saving and Samsung or Xiaomi not tried yet.
- [ ] **Notifications on Android 10 and 13** (Milestone 9, part 2): an offer shows as a heads-up notification with Accept, Decline and Trust…, and Accept starts the transfer notification. On Android 13 and later, after refusing notifications on the welcome screen, transfers still run (the service shows in the task manager instead).
- [ ] **Trust… from a notification** (Milestone 9, part 2): opens Passa on the verification codes, and the offer comes back after they're compared. Only Accept and Cancel were tapped on the emulator.
- [ ] **Sharing from other apps** (Milestone 9, part 3): Photos (several images), the Files app, a browser's download and a messaging app's attachment all send through "Passa" in the share sheet. On the emulator only `am start` shares were tried, one file at a time.
- [ ] **Direct share shortcuts** (Milestone 9, part 3): after sending to a device, it shows in the share sheet's top row with Passa's badge, and tapping it sends without the chooser. The emulator's shell can't open the full share sheet, so only the shortcut's intent was tried.
- [ ] **Scanner on a real camera** (Milestone 9, part 4): the camera picture stays inside the rounded box, under the text, with the corner brackets on top. The emulator's camera shows black.
- [ ] **Leaving the screen** (Milestone 9, part 4): with "Receive with Passa closed" off, the phone disappears from the Windows app within a second or two of going to the home screen or the recent apps screen, and comes back when Passa opens. Swiping Passa away in the recent apps screen leaves it gone. Closing the Windows app from the tray (Quit) removes it from the phone at once.
- [ ] **Receive with Passa closed** (Milestone 9, part 4): with it on, the phone stays in the Windows app's list with Passa closed and the screen off for an hour, and receives a file then. "Turn off" on the notification turns it off. Check the battery use it shows in Settings › Battery. Tried on an Android 16 emulator for a minute only.
- [ ] **Android 17 local network protection** (Milestone 9): with the "Nearby devices" permission refused, Passa explains what's wrong instead of finding nothing. Check once Android 17 enforces it.
