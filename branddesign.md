# Passa brand and design brief

This brief is for the UI designer. It describes what Passa is, how it should feel, and what to design, so the four apps (Windows, macOS, Android and iOS) look like one product while still feeling at home on each platform.

Decided items are stated plainly. **Proposals** are starting points for you to refine. §13 lists the decisions made while writing this brief and the questions still open.

Related documents: [mission.md](mission.md) (what Passa is for), [roadmap.md](roadmap.md) (Milestones 7–10 are the apps), [architecture.md](architecture.md) §4 (everything the apps can show).

---

## 1. Passa in one paragraph

Passa sends files between your own devices on the same Wi-Fi. There are no accounts, no cloud and no setup: open the app on two devices, pick a file, pick a device, done. It should feel as easy as **handing something to someone across the room**. Files go directly from device to device, encrypted, and nothing passes through the internet. The receiver accepts each transfer unless they've chosen to trust the sender.

**Who it's for:** people with devices on more than one platform (a Windows PC, an Android phone, a MacBook), and households and small offices sharing files on one network. Most are not technical. A first-time user should send a file in under 10 seconds without instructions.

## 2. Name and idea

**Passa** is Swedish, and it means two things:

- **to pass**, as in passing a ball or handing something over;
- **to fit or suit**, as in "det passar": it fits, it works, it's just right.

The brand plays on both. Passa *passes* your files across the room, and it *fits* into each device, looking and behaving like it belongs there. The first meaning drives the logo and motion (§5, §9). The second drives the design approach (§3): native, unfussy, at home on every platform.

Always write the name **Passa**: capital P, never all caps, never "PASSA" or "passa" in running text. (Lowercase is fine in technical identifiers such as `passa://` links.)

## 3. Design approach: native first

**Decided.** Each app is built with its platform's own controls, navigation and layout patterns:

| Platform | Design system | UI framework |
|---|---|---|
| Windows | Fluent 2 (Windows 11) | WinUI 3 |
| macOS | Apple Human Interface Guidelines | SwiftUI |
| iOS | Apple Human Interface Guidelines | SwiftUI |
| Android | Material 3 | Jetpack Compose |

Don't design a custom component library. Passa is a utility people open for a few seconds; it should behave exactly like the system they're on. Consistency comes from a shared **brand layer** on top of the native components:

| Shared across platforms (the brand layer) | Native on each platform |
|---|---|
| Logo, app icon concept, the arc mark | Buttons, lists, dialogs, sheets, menus, navigation |
| Ember accent and its usage rules | Typography (system fonts) and type scale |
| The "toss" motion for sending | Standard transitions, gestures, haptics |
| Device-type and trust-state visuals | Window chrome, materials (Mica, vibrancy, Liquid Glass) |
| Wording, terminology and tone | Icon set (Fluent, SF Symbols, Material Symbols) |
| Empty states and the success moment | Settings layout, permission prompts |
| Layout of the three signature views (below) | |

**Three signature views** carry the brand and should look recognizably the same everywhere, built from native parts:

1. **The device list:** who you can send to.
2. **The incoming offer prompt:** someone wants to send you something.
3. **The transfer view:** progress, speed and the result, ending in a small success moment.

## 4. Personality

**Warm and friendly**, but grounded: Passa is a helpful object, not a mascot. Think of a friend handing you something across the table.

| Passa is | Passa isn't |
|---|---|
| Warm, approachable, human | Cute, childish, jokey |
| Calm and confident | Loud, salesy, exclamation-heavy |
| Simple and direct | Technical, full of jargon |
| Honest about what's happening | Vague ("Something went wrong") |
| Quietly delightful in small moments | Animated for the sake of it |
| Trustworthy about security | Alarming or paranoid |

Warmth comes mainly from **color** (Ember), **soft shapes** (generous corner radii where the platform allows), **gentle motion** (the toss) and **plain, kind wording**. It doesn't come from illustrations everywhere, emoji or playful copy in serious moments (errors, security).

**Shapes (decided).** All four apps should feel equally soft. Apple's and Material's default corners already are, so macOS, iOS and Android use them as they are. Fluent's defaults (4 px controls, 8 px cards) look square next to them, so the Windows app goes one step rounder, still with native WinUI controls:

| Windows element | Radius |
|---|---|
| Buttons, text fields, combo boxes, navigation items | 8 px |
| Small panels and settings rows | 10 px |
| Cards, dialogs, flyouts, the tray popup, notifications drawn by Passa | 12 px |
| Device tiles (a signature view) | 16 px, the same as on iOS and Android |

Toggle switches, progress bars and system-drawn surfaces (window corners, system notifications) keep the system's shape.

## 5. Logo

**Existing concept (from the product owner), to refine, not replace:**

> Two small dots joined by a high, open arc, with a larger Ember dot at the top of the arc, mid-flight. It reads as a toss between two devices, scales to a favicon, and gives the motion language for free.

- The two small dots are the two devices; the arc is the path; the larger Ember dot is the thing being passed, caught at its highest point.
- The arc should feel **light and easy**, like an underhand toss, not a rocket or a sharp "send" arrow.
- Keep the mark simple enough to read at 16 × 16 px.

**Please deliver:**

- The **mark** on its own, and a **wordmark** ("Passa") with a lockup of both, set in the brand typeface (§8).
- **Color versions:** full color (Ink dots and arc, Ember dot) on light backgrounds, a version for dark backgrounds, a one-color Ink version and a one-color white version.
- **Clear space** and **minimum size** rules.
- **Monochrome glyphs** of the mark for system places that require them (§6).

## 6. App icon and system glyphs

**Concept (decided):** an **Ember rounded square with the arc and dots in Ink.** Keep Ink on Ember: it passes contrast (5.5:1), while white on Ember doesn't (§7).

Each platform has its own icon rules, so the concept needs a version for each:

| Platform | What to deliver |
|---|---|
| **iOS** | App icon in Apple's current layered format (Icon Composer), with light, dark and tinted/clear appearances. The arc and dots work well as a foreground layer over the Ember background. |
| **macOS** | App icon in the system's rounded-square shape (Icon Composer, same layers as iOS). A **menu bar glyph**: a monochrome template image of the mark (black + transparency, about 16 pt tall), which macOS tints for light and dark menu bars. |
| **Android** | An **adaptive icon** (Ember background layer + Ink foreground layer, 108 dp canvas, mark inside the 66 dp safe zone), a **themed (monochrome) icon** layer for Android 13+, a monochrome **notification icon** (24 dp, white on transparent, shown during transfers), and the 512 × 512 Play Store icon. |
| **Windows** | App icon for MSIX: the Square44x44 sizes (including the unplated 16, 24, 32, 48 and 256 px versions for the taskbar and Start), the Square150x150 and Wide310x150 tiles, and the store logo. **Decided: keep the Ember rounded square** on Windows too, even though Windows 11 icons usually have no plate, so Passa is recognized at a glance on every platform. A **tray icon** in 16 × 16 px (plus 20, 24 and 32 for display scaling), in light and dark versions so it reads on both taskbar colors. |
| **Explorer's right-click menu and share sheets** | These use the app icon; check it still reads at 16 px. |

**Tray and menu bar states (decided).** The Windows tray icon and the macOS menu bar glyph each come in three states, so users can tell at a glance whether others can send to them:

| State | Look (proposal) |
|---|---|
| **Receiving on** (normal) | The full mark |
| **Receiving off** | Dimmed or outlined mark |
| **Transfer in progress** | A variant that suggests activity, e.g. the dot raised on the arc. Static: the menu bar and tray shouldn't animate continuously. |

Each state needs both light and dark versions on Windows. On macOS it's a template image, which the system tints.

## 7. Color

### The palette (proposal)

**Ember** and **Ink** are the brand colors (named by the product owner). The values below are **proposals**: adjust them freely, but keep the contrast rules in the next section. Contrast ratios were calculated with the WCAG 2.x formula.

| Token | Proposal | Role |
|---|---|---|
| **Ember** | `#F2683C` | The brand color: app icon background, the flying dot, brand moments, large accents. Warm coral-orange. |
| **Ember Deep** | `#B8441C` | Ember for **light mode** text, links and filled buttons with white labels (5.4:1 on white). |
| **Ember Light** | `#FF8A5C` | Ember for **dark mode** text, links and accents (7.6:1 on Night). |
| **Ink** | `#1F1A24` | Near-black with a slight warm-violet cast: primary text in light mode, the arc and dots in the logo. |
| **Ink Muted** | `#6B6470` | Secondary text in light mode (5.7:1 on white). |
| **Paper** | `#FAF6F2` | Optional warm off-white for brand surfaces (onboarding, empty states, the website). Ink on Paper is 15.9:1. |
| **Night** | `#1A1720` | Warm dark background for brand surfaces in dark mode. |
| **Night Surface** | `#26222D` | Raised surfaces on Night. |

Semantic colors (proposals; on Android and Windows prefer the platform's own success/error roles where they exist):

| Token | Light mode | Dark mode |
|---|---|---|
| Success | `#2E7D5B` (5.0:1 on white) | `#5CC495` (8.2:1 on Night) |
| Warning | `#8A6100` (5.5:1 on white) | `#F2B84B` (9.9:1 on Night) |
| Error | `#C62828` (5.6:1 on white) | `#FF8A80` (7.8:1 on Night) |

Error red and Ember are both warm. Make sure they never look alike: errors always come with an icon and words, never color alone.

### Contrast rules (decided)

These follow from Ember being a light, warm color:

| Combination | Ratio | Use |
|---|---|---|
| Ink on Ember | 5.5:1 ✅ | Text, icons and the logo on Ember surfaces |
| White on Ember | 3.1:1 ❌ | **Never for text or icons.** (Fine for large non-text shapes.) |
| Ember on white | 3.1:1 ❌ | **Never for text**; fine for large graphics, the logo dot, progress bars, focus indicators (3:1 is the minimum for non-text UI). |
| White on Ember Deep | 5.4:1 ✅ | Filled buttons in light mode |
| Ember Deep on white | 5.4:1 ✅ | Links and accent text in light mode |
| Ember on Night | 5.7:1 ✅ | Accent text in dark mode |
| Ink on Ember Light | 7.3:1 ✅ | Filled buttons in dark mode |

Native filled buttons put white text on the accent color, so **don't set plain Ember as the app's accent color** on any platform. Use Ember Deep in light mode and Ember Light (with Ink labels) in dark mode.

### How much Ember

Ember is a spice, not a background. Most of each screen is the platform's own neutral surfaces. Ember appears in:

- the primary action on a screen (e.g. **Send**, **Accept**);
- the transfer progress bar and the flying dot;
- selected device states and focus;
- brand moments: onboarding, the success moment, empty states.

As a rule of thumb, no more than about 10% of a screen should be Ember, outside onboarding.

### Accent color and platform theming

- **Windows and macOS** let users pick a system accent color. Passa uses **its own accent** (Ember Deep / Ember Light) for its primary actions and progress, so it's recognizable. Everything else (selection highlights in standard lists, text fields) can follow the system.
- **Android** offers dynamic color (Material You). **Decided:** Passa doesn't use it. The Material 3 theme is built from Ember as the seed color, the same on every phone, so Passa keeps its identity across platforms. (Contrast rules still apply: check the generated theme's primary and on-primary colors against §7.)
- **Light and dark mode:** every screen in both, following the system setting. There's no in-app theme switch.

## 8. Typography

**Decided: system fonts only in the apps.** They're tuned for each platform's rendering, support every language and respect the user's text size settings.

| Platform | Font | Type scale |
|---|---|---|
| Windows | Segoe UI Variable | Fluent type ramp |
| macOS, iOS | SF Pro (and SF Pro Rounded where a softer feel suits, e.g. the verification code) | Apple text styles with Dynamic Type |
| Android | Roboto (Material 3 default) | Material 3 type scale |

Rules:

- Use **tabular (fixed-width) figures** for numbers that change: sizes, speeds, percentages, time left, so they don't jitter.
- The **6-digit verification code** is the one place where type size is part of the brand: large, spaced in two groups (`482 913`), easy to compare across two screens held side by side.
- **Fingerprints** (shown in trust details as `MFRG-GZDF-MZTW-Q2LK-NNWG-23TP`) use a monospaced font so groups line up.
**Brand typeface (decided: designer picks one).** For the wordmark and marketing only (website, store listings, the brand summary), never inside the apps. Choose a rounded or humanist sans that echoes the soft curve of the arc. It must have an **open or free license** that allows use in the logo, on the web and in store graphics without fees (for example the SIL Open Font License, as most Google Fonts use). Record the font, its version and its license with the deliverables.

## 9. Motion: the toss

The logo is the motion language. The signature animation is **the toss**: when a transfer starts, an Ember dot leaves the sending device, travels along a high, open arc and lands on the receiving device.

- **Where:** at the start of a send (from the picked files or this device toward the target device in the device list), and as a small version on the receiving side when files arrive. Progress itself is a normal native progress bar in Ember; don't animate the toss continuously during long transfers.
- **Feel:** an underhand toss: a gentle ease-out climb and a soft landing (ease-in, with a slight settle). Proposal: about 400–600 ms in total. No bouncing or overshoot beyond a subtle settle.
- **Success moment:** when a transfer completes, a brief, calm confirmation (e.g. the dot settling into a check mark). Under 1 second, no confetti.
- **Reduced motion:** when the system's "reduce motion" setting is on, replace the toss with a short fade or a static state change. Never rely on motion to show what happened.
- Everything else uses the platform's standard transitions.

## 10. Imagery and icons

- **Icons:** each platform's own set: Fluent System Icons (Windows), SF Symbols (macOS, iOS), Material Symbols (Android). Pick equivalent metaphors on each platform (table below), so the same idea looks related everywhere.
- **Custom icons** only for brand concepts the system sets don't cover: the arc mark, and possibly a "send" glyph derived from the arc.
- **Illustrations:** few and simple. They're for onboarding and empty states only, built from the arc, dots and device outlines, in Ember, Ink and Paper/Night. No people or mascots.

Concepts that need a consistent icon on every platform:

| Concept | Notes |
|---|---|
| Device types: **desktop, laptop, phone, tablet**, and **unknown** | Shown on every device tile. These are the only types the protocol knows. |
| **Trusted** device | A positive, calm mark (e.g. a shield or check). Must not look like a "verified account" badge. |
| **Blocked** device | Neutral and quiet (e.g. a circle with a slash). Blocked devices appear only in settings, not in the device list. |
| Send, receive, cancel, retry | Native icons |
| Folder vs. file in an offer | Native icons |
| QR code pairing, manual address entry | Native icons |

## 11. Voice and wording

Passa talks like a helpful friend who knows networking but never shows off. English only at launch; keep layouts flexible for translation later (allow about 30% longer text, and no text in images).

**Principles:**

- **Short and plain.** "Send", not "Initiate transfer".
- **Say what happened and what to do next.** Every error names the problem in everyday words and offers a next step.
- **Calm about security.** Explain, don't alarm.
- **Sentence case** everywhere: buttons, titles, menus.
- **No exclamation marks**, except possibly in the first-run welcome.
- **Address the user as "you"**, and the other device by its name: "Send to **Anna's iPhone**".

**Terminology (use these words consistently on every platform):**

| Use | Don't use | Notes |
|---|---|---|
| device | peer, node, endpoint, host | |
| send / receive | transfer (as a verb), push, upload | "Transfer" is fine as a noun in lists: "Transfers" |
| accept / decline | approve / reject, allow / deny | For incoming offers |
| trust / trusted | pair, paired, verified | Trusting is one-way: a device you trust can send without asking |
| block / blocked | ban | |
| verification code | SAS, PIN, pairing code | The 6-digit code both screens show |
| device name | hostname | |
| receive folder | download directory, output path | |
| on this network / nearby | LAN, subnet, local network segment | |

**Examples, based on what the core actually reports** (architecture.md §4):

| Situation | Example wording |
|---|---|
| Incoming offer | **Anna's iPhone** wants to send you **3 files** (24 MB): *Holiday.jpg, Beach.jpg, Notes.pdf* · **Accept** / **Decline** |
| Trust prompt | **Trust Anna's iPhone?** Check that both screens show the same code. Trusted devices can send to you without asking. |
| Verification code | **482 913** · Does Anna's iPhone show the same code? · **Yes, it matches** / **No** |
| Declined | Anna's iPhone declined the files. |
| Done | Sent 3 files to Anna's iPhone. |
| No devices found | Looking for devices… Open Passa on another device on the same Wi-Fi. *Can't find it?* → QR code / enter address |
| UDP blocked (firewall) | **Couldn't reach Anna's iPhone.** A firewall might be blocking Passa. *How to fix it* |
| A different device answered | **This isn't the device you expected.** For your safety, nothing was sent. |
| Connection lost | **The connection was lost.** Make sure both devices are still on the same Wi-Fi, then try again. |
| Some files failed | Sent 2 of 3 files. *Notes.pdf* couldn't be read. |
| Not enough space | Anna's iPhone doesn't have enough space for these files. |
| Port in use | Another app is using Passa's network port. Passa picked a different one; devices will still find you. |

## 12. What to design

### Core screens (all four platforms, light and dark)

1. **Device list** (signature view): nearby devices, each as a tile or row with name, device-type icon, trust state and short fingerprint (e.g. `MFRG`, shown subtly). This device's own name. Searching state, empty state (§11), and the "Can't find it?" path to QR and manual address.
2. **Sending:** pick files or a folder (native pickers), drag and drop onto a device (Windows, macOS, iPad), and the share sheet / "Send to" entry points. Then the toss (§9).
3. **Incoming offer prompt** (signature view): sender name and device type, short fingerprint, number of files, total size and the first few names. Accept, Decline, and "Trust this device" (which leads to verification). It must work as an in-app prompt, a system notification (all platforms) and a tray / menu bar popup (Windows, macOS).
4. **Transfer view** (signature view): progress, speed, time left, per-file results, cancel, and the end states: completed, partly failed, declined, cancelled, failed with a reason.
5. **Verification** (trust): the 6-digit code, large, with "matches" / "doesn't match". Shown on both devices: the asking device asks the question, the other device just shows the code.
6. **Pairing:** this device's QR code, scanning a QR code (mobile), and entering an address manually.
7. **Trusted and blocked devices:** list, untrust, block / unblock, with the full fingerprint in details.
8. **Settings:** device name, receive folder (desktop), receiving on or off, about.
9. **Onboarding / first run:** one or two screens at most. The core message: open Passa on your other device too. Plus the permission screens each platform needs (Local Network on Apple platforms, nearby devices and notifications on Android). **Decided:** first run never asks for a device name. Passa uses the device's own name (e.g. "Anna's iPhone"), shows it on the welcome screen with a way to change it, and it can be changed in Settings later. **Windows exception:** when the PC's name looks generated (e.g. "DESKTOP-4F7K2Q"), the welcome screen asks "What should others see this PC as?" instead, pre-filled with a suggestion such as "Anna's PC" from the Windows account. A name that looks chosen by a person is used without asking, as on the other platforms.
10. **Errors:** the cases in §11, inline where possible, not as modal dialogs.

### Platform-specific surfaces

- **Windows:** tray icon and its popup (recent transfers, receiving on/off), and "Send with Passa" in Explorer's right-click menu (the Windows 11 main menu and the classic "Send to" submenu), which opens a compact device picker.
- **macOS:** menu bar item and its popover, the Share menu extension. The extension only picks a device; it hands the files to the Passa app, so the sheet closes at once and progress continues in the menu bar.
- **Android:** the foreground-service notification during transfers (with progress and cancel), the share target.
- **iOS:** the share extension (a compact device picker plus progress). The iOS app only receives while it's open; the empty state should say so kindly.

### States to cover

For each signature view: empty, loading/searching, normal, many items (e.g. 20 devices, 5,000 files), very long names (device names can be up to 63 bytes: 63 English letters, fewer with accented letters or emoji), errors, and both appearances.

### Accessibility (required)

- WCAG 2.2 AA contrast (§7), including focus indicators.
- Dynamic Type / text scaling up to the largest accessibility sizes on iOS and Android; text scaling on Windows and macOS.
- Screen readers: every icon-only control has a label; progress is announced at sensible intervals.
- Color is never the only signal (trust states, errors, success).
- Touch targets at least 44 × 44 pt (iOS) and 48 × 48 dp (Android).
- Reduced motion respected (§9).

### Deliverables

1. Logo package (§5) as SVG plus PNG exports.
2. App icons and system glyphs for every platform (§6), in the sizes and formats each platform's build expects.
3. **Color tokens** for light and dark, as a table and a JSON or Figma variables export, with the final hex values and contrast ratios.
4. Key screens per platform in Figma: the three signature views on all four platforms, plus the other core screens on at least one desktop and one mobile platform.
5. **Motion spec** for the toss and the success moment (durations, easing curves, reduced-motion fallback), ideally with a short prototype or Lottie/video reference.
6. A one-page **brand summary** (logo, colors, typeface, voice), which the website and store listings will later be based on.

**Not in scope now (decided):** store screenshots, store listings and the website. They're designed at release (roadmap.md, Milestone 12), when the apps exist and real screenshots can be taken.

## 13. Decisions and open questions

Decided with the product owner (2026-11-14):

| Question | Decision | See |
|---|---|---|
| Windows app icon: the Ember square plate, or the mark alone as Windows 11 icons usually are? | Keep the Ember square, for recognition across platforms | §6 |
| Android: Material You dynamic color, or a fixed Ember theme? | Fixed Ember theme; no dynamic color | §7 |
| A brand typeface for the wordmark and marketing? | Yes: the designer picks a rounded or humanist sans with an open or free license | §8 |
| Should the tray and menu bar icons show whether receiving is on? | Yes: on, off (dimmed or outlined) and transfer in progress | §6 |
| Store screenshots, store listings and website: now or later? | Later, at release (Milestone 12); only the brand summary now | §12 |
| First run: ask for a device name, or use the device's own? | Use the device's own name; changeable on the welcome screen and in Settings | §12 |
| Windows PCs with generated names like "DESKTOP-4F7K2Q"? | Only then, the first run asks for a name, pre-filled with a suggestion ("Anna's PC") | §12 |
| Explorer: the classic "Send to" submenu, or Windows 11's main right-click menu? | Both: "Send with Passa" in the main menu, plus the classic "Send to" submenu | §12 |
| macOS Share menu extension: send by itself, or through the app? | Hand the files to the Passa app, which sends them and shows progress in the menu bar | §12 |

Still open:

| Question | Status |
|---|---|
| Tagline for the store listings and website | The product owner and designer decide later. The designer is welcome to propose options with the brand summary. Starting ideas: "Pass it on." · "Files, across the room." · "From your device to theirs, nothing in between." |

Product decisions that affect the design but aren't the designer's to make (from roadmap.md, "Decisions to confirm later"): minimum OS versions (proposed Android 8.0, macOS 13, iOS 16) and the bundle and package ID prefix (placeholder `app.passa`).
