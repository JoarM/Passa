# Android ↔ Windows test (Milestone 9)

Checks the Android app and the Windows app together on a real phone and a real
network: what the emulators couldn't (docs/release-tests.md, Android). Steps
marked **(P)** are on the phone, **(W)** on the Windows PC.

## 1. Set up

Use the builds from CI (the "passa-android-debug" and "passa-windows-x64"
artifacts of a green run on master).

**(W) Install the Windows app.** In PowerShell as administrator, trust the
development certificate once, then install the package:

```powershell
Import-Certificate -FilePath "passa-dev.cer" -CertStoreLocation Cert:\LocalMachine\TrustedPeople
Add-AppxPackage "Passa.App_0.1.0.0_x64.msix"
```

If an older Passa is installed and the install fails, remove it first under
Settings › Apps › Installed apps.

**(W) Network.** The PC's network must be **Private** (Settings › Network &
internet › Wi-Fi or Ethernet › the network › Private). Passa's firewall rule
doesn't cover public networks.

**(P) Install the Android app.** Copy `app-debug.apk` to the phone (USB, a
cloud drive or email) and open it; allow installs from that app when Android
asks. Or, with USB debugging on: `adb install -r app-debug.apk`.

**(P)** Open Passa, tap Continue, and allow "Nearby devices" and
notifications.

**(both)** The phone on the same Wi-Fi as the PC (not a guest network; the PC
may be on Ethernet in the same home network). Write down the phone's model and
Android version.

## 2. Checks

For each, note whether it worked, and take a screenshot of anything that looks
wrong or reads oddly.

1. **Discovery.** With Passa open on both, each shows the other under Nearby
   devices within about 10 seconds. If not, note that discovery failed, then
   connect by hand: (P) Pair with a QR code › Connect by address shows "This
   phone's address"; (W) Enter address, and type it in.
2. **Pair with a QR code.** (W) Show QR code. (P) The QR button at the top ›
   Scan a QR code (allow the camera). The PC shows as trusted on the phone.
3. **Phone → PC.** (P) Send files › pick a few photos › the PC. (W) Accept.
   They're in Downloads\Passa.
4. **Share sheet.** (P) In Photos or Gallery, select 3 photos › Share ›
   Passa › the PC. Then share again: the PC should be in the share sheet's top
   row with Passa's badge; tapping it sends straight away.
5. **PC → phone, Passa open.** (W) Right-click a file in Explorer › Send with
   Passa › the phone. (P) The offer sheet shows; Accept. The file is in the
   Files app under Download › Passa, and "Open folder" opens that folder.
6. **PC → phone, Passa in the background.** (P) Go to the home screen. (W)
   Send again. (P) A notification asks, with Accept, Decline and Trust… (Trust…
   only if the PC isn't trusted). Accept from the notification: a "Receiving
   from …" notification shows progress, and "Received …" when done.
7. **Large file with the screen off.** (W) Send a 1–2 GB file. (P) Turn the
   screen off right after accepting. It should finish. Note the speed shown
   (MB/s), and the same for a large file from the phone to the PC.
8. **Folders.** A folder each way, with subfolders, arrives with the same
   structure.
9. **Cancel.** During a large transfer, (P) Cancel in the notification. Both
   sides say it was cancelled, and no partial file is left on either.
10. **Trust with codes.** (W) Remove trust for the phone in settings, then on
    an offer from it choose Trust…. Both screens show the same 6-digit code.
11. **Leaving and closing.** (P) Go to the home screen: within a second or
    two the phone is gone from the PC's list; open Passa and it's back. Open
    the recent apps screen: it's gone again; swipe Passa away there and it
    stays gone. (W) Quit Passa from the tray: it's gone from the phone at
    once.
12. **Receive with Passa closed.** (P) Settings › turn on "Receive with
    Passa closed", then go to the home screen and turn the screen off. A
    "Ready to receive" notification stays. After a few minutes, (W) send a
    file: the phone asks in a notification, and the PC still lists it.
13. **Wi-Fi off.** (P) Turn Wi-Fi off: Passa says it's not on Wi-Fi. Turn it
    back on: the PC shows up again.

## 3. Report back

The phone model and Android version, which checks passed, screenshots of
anything wrong, and the speeds from check 7. Failures that need fixing go on
the roadmap; checks that pass get ticked in docs/release-tests.md.
