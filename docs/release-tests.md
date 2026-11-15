# Tests to run before release

Checks that couldn't be done when the work was built, usually for lack of a
device. CI covers the logic and builds; these need real hardware, a real
network or a person looking at the screen. Each one says where it came from.
Run them all before Milestone 12 (Release), and tick them here with the date
and what was used.

## Across platforms

- [ ] **Cross-machine test** (Milestone 5): large files and folders between Windows and macOS with `passa-cli`, over Wi-Fi and Ethernet. Steps and tables: [cross-machine-test.md](cross-machine-test.md).
- [ ] **Windows app and macOS app together** (Milestones 7–8): each finds the other, files and folders go both ways, trust and verification codes work, and blocking one hides the other's offers without telling it.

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
