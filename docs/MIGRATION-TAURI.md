# Moving Zrzur Desktop from Electron to Tauri 2

Status: in progress on branch `feat/tauri-2` (started 2026-12-05).

**Two apps for now (owner, 2026-12-05).** The Electron app stays as it is
(`main`, untouched). The Tauri app is built and tested beside it as a
*preview build* until it works fully; see *Preview build* below. Since
2026-12-06 the preview build is also called **Zrzur** (owner: no "Preview"
in what people see).
Decision: the owner chose Tauri 2 as the only desktop framework (workspace
`docs/DECISIONS.md`, D9). This file is the audit, the feature-parity list and
the record of what moved where. Keep it current while the work goes on.

## What the app is

One window showing the Zrzur web app from its own address
(`https://app.zrzur.com`, `https://beta.zrzur.com` for the beta), with the
desktop around it: tray, notifications, unread badge, game keys, screen
picker, links, a start-up and an offline page. The Electron app did the same;
the web app does not change.

The Tauri app keeps that shape: the system's web view (WebView2 on Windows,
WKWebView on macOS, WebKitGTK on Linux) shows the same address, a Rust core
does what Electron's main process did, and a small script (the *bridge*) gives
the page the same `window.native` and `window.desktopConfig` it had.

### Why the page still comes from its address, not from a copy in the app

The brief asked to bundle a pinned build of Zrzur Web. That was not done,
deliberately:

- The Electron app never bundled it; it loaded `BUILD_URL`. Keeping that
  keeps sign-in, cookies, the service worker, push and every server rule
  exactly as they are.
- A bundled page runs from another origin (`tauri://localhost`,
  `http://tauri.localhost`). The API, the file server and the voice servers
  would have to accept that origin (CORS, cookies): changes to the backend,
  which this migration must not make.
- The web app ships several times a week; a bundled copy would lag behind
  and need an app update for each web fix.

A development address is still configurable (`ZRZUR_DESKTOP_URL`,
`--force-server`, unpackaged builds only), as before. If the owner wants a
bundled page later, it needs a backend change first; see *Open questions*.

## Audit of the Electron app (2026-12-05)

Electron 44.9.1, Electron Forge 7.11, TypeScript 4.5, `electron-store`,
`uiohook-napi` (game keys, in a utility process), `auto-launch`,
`discord-rpc` (switched off: empty client id), `node-pipewire` (Linux
Wayland screen-share sound). Updates: a Squirrel flow for Windows only, off
unless `ZRZUR_ENABLE_UPDATES` and a feed are set; no feed is built in, so
installed apps do not update. Nothing is signed. No secrets are used in CI.

The full list of what the page can call, every window, every event and every
setting is below as the parity list. File references are to the Electron
sources as they were at `d1a4514`.

## Feature parity

Legend: **done** works in the Tauri app and was tested on the platform
named; **ported** written, not yet tested end to end; **to do**; **limit**
the platform cannot do it (see *Platform limits*).

### Window and app

| Feature | Electron | Tauri |
|---|---|---|
| One window, background `#0D0E16`, no throttling while hidden | `window.ts:114` | done (Windows): WebView2 timer flags, `background_throttling(Disabled)` on macOS |
| Own title bar on Windows/Linux (`customFrame`), traffic lights at 8,8 on macOS | `window.ts` | done (Windows); macOS overlay title bar, to test on a Mac |
| Drag regions of the page's title bar | Chromium `-webkit-app-region` | done: WebView2 reads it; the bridge also starts a drag (macOS, Linux) |
| Window place and size kept, restored only if the top strip is visible | `windowPlace.ts` | ported (`window_place.rs`), tests ported |
| Minimum 940×500, default 1280×720 centred | `windowPlace.ts` | ported |
| Close and minimise to tray, start hidden (`--hidden`, `startMinimisedToTray`) | `window.ts:85,163` | done (Windows) |
| Single instance, second start brings the window back and passes a link | `main.ts:100,205` | done (Windows) |
| Start with the computer | `auto-launch` | done (`tauri-plugin-autostart`) |
| Zoom (Ctrl/Cmd +, -, 0), reload (F5, Ctrl/Cmd+R) | `window.ts:191` | ported (bridge) |
| macOS app menu (Edit, View, Window, Help) | `appMenu.ts` | ported (`menu.rs`), in the app's language (seven), to test on a Mac |
| About panel (version, commit, source link) | `buildInfo.ts` | ported (tray "About" opens a small local page) |
| Hardware acceleration switch, restart | `main.ts:95` | done (Windows: `--disable-gpu`) |
| Crashed page reloads itself (at most once a minute) | `main.ts:299` | done (Windows) |
| Offline page with back-off retries, in the app's language | `unreachable.ts` | done (local page, 7 languages) |
| Start-up / update window | `startup/*` | replaced by the Tauri updater (see Updates) |

### Tray, badge, notifications

| Feature | Electron | Tauri |
|---|---|---|
| Tray: title, version, About, Source code, Show/Hide, Quit, 7 languages | `tray.ts` | done (Windows) |
| Unread badge: Windows overlay dot, macOS dock text, Linux count | `badges.ts` | done (Windows); macOS/Linux ported |
| Taskbar flash for a ringing call | `flashFrame` | done (Windows) |
| Notifications with the person's picture, click opens the chat | Chromium | done (Windows: own toasts, click and close tested); macOS/Linux: notification plugin |
| App identity for notifications (AUMID, Linux desktop name) | `main.ts:75,90` | done (Windows) |

### Links and navigation

| Feature | Electron | Tauri |
|---|---|---|
| Only the app's origin in the window; redirects off it blocked | `main.ts:235` | done |
| Other links in the browser (http, https, mailto; no credentials) | `main.ts:273` | done |
| `zrzur://` and `zrzur-beta://` links, the same rules | `deepLink.ts` | ported (`deep_link.rs`, tests ported) |
| Sign-in window for Steam, Twitch, GitHub, Battle.net | `signIn.ts` | ported (`sign_in.rs`, own data store, nothing kept) |
| Downloads | Chromium default | done: saved to Downloads with a free name |

### Calls, screen, keys

| Feature | Electron | Tauri |
|---|---|---|
| Microphone, camera, notifications allowed for the app's origin only | `frameGuard.ts` | done (Windows) |
| Screen picker of the page with pictures and app icons | `desktopCapturer` | done (Windows): own capture (Windows.Graphics.Capture), no web view picker or bar, no yellow border |
| Share at the chosen quality (size, frame rate) | Chromium | done (Windows): tested 1080p→720p, 360p, 15–30 FPS |
| Computer sound with a share, without the call's own voices | `loopback` | ported (Windows, WASAPI process loopback) |
| macOS screen share | system picker | to do (ScreenCaptureKit) |
| Linux screen share | portal | limit (see below) |
| Game keys: hold to talk/mute, toggles, mouse buttons, from any app | `uiohook-napi` | done (Windows: own hook, keys fed by the page while in front); macOS event tap and Linux X11 ported |
| Keys released on lock and sleep | `powerMonitor` | ported (`power.rs`) |
| Push-to-talk fallback (Ctrl/Cmd+Shift) | `globalShortcut` | not needed: the game keys above cover it on every platform the fallback ran on |
| Activity sharing (rich presence: process scan, local pipes, browser extension) | `activity/*` | done (Windows): `src-tauri/src/activity/`, end-to-end tested (pipe game, extension pairing, refusal of web pages, detection, icons); macOS/Linux ported, no program icons yet |
| **Game overlay** (new, not in the Electron app): who is in the call, who speaks, muted, deafened, in a corner over a game | — | done (Windows): `overlay.rs`, `pages/overlay.html`, `native.overlay` in the bridge; tray › Game overlay (on, over other apps, only who speaks, corner, 10 s preview). Needs the web app's `OverlayWorker` (web branch `feat/desktop-overlay`). macOS/Linux: none, as with Discord |
| Wayland screen-share sound (PipeWire virtual sink) | `virtualMic.ts` | limit until Linux calls work |
| Spelling suggestions menu, add to dictionary | `window.ts:226` | WebView2 shows its own menu with suggestions; macOS/Linux to check |

### Settings and data

| Feature | Electron | Tauri |
|---|---|---|
| `desktopConfig` keys and defaults | `config.ts:60` | done, same names |
| Existing settings kept | `%APPDATA%\Zrzur\zrzur-desktop.json` | done: the same file is read and written directly (unknown keys kept); the preview build uses its own folder |
| Signed-in session kept | Chromium profile | **not possible**: another web engine's storage. People sign in once after the move; nothing is deleted |

## Platform limits found so far

- **Linux calls.** The WebKitGTK that distributions ship is built without
  WebRTC (`ENABLE_WEB_RTC=OFF`; checked on Ubuntu 26.04, WebKitGTK 2.52.6).
  Text chat works; calls and screen sharing do not. Ways out, none done:
  a WebKitGTK with WebRTC (Flatpak with a runtime that enables it), or a
  native media engine (LiveKit's Rust SDK) for Linux. Needs a decision.
- **macOS** is not tested on a Mac: there is none here. What is checked
  without one (2026-12-06): `cargo clippy -D warnings` for Apple silicon and
  Intel, normal and preview build, no warning left (the Windows-only parts
  are kept out of the macOS build); the Info.plist words for microphone,
  camera and the computer's sound, the hardened-runtime entitlements; wry
  answers WKWebView's microphone and camera requests itself (macOS then asks
  the person once, with those words); the menu bar now speaks the app's
  language (seven, `pages/strings.json`) and follows a change of it.
  Screen sharing on macOS is still missing (WKWebView has no screen capture
  for apps by default; needs ScreenCaptureKit or WebKit's own capture, to do
  with a Mac at hand).
- **Testing on a Mac:** "Desktop builds" → Run workflow on the branch, with
  *preview* ticked: the .dmg holds the test build (id, settings and
  `zrzur-preview://` of its own; also named Zrzur.app, so it replaces an
  installed Zrzur.app: keep the released one elsewhere while testing). Signed ad hoc, so
  macOS asks once (right click → Open). Locally on a Mac:
  `ZRZUR_PREVIEW=1 pnpm tauri build --config src-tauri/tauri.preview.conf.json`.
- **Type-checking for macOS on Windows** (no linking): one C helper
  (`objc2-exception-helper`) wants a C compiler for Apple; point
  `CC_aarch64_apple_darwin` / `AR_aarch64_apple_darwin` at a stand-in that
  writes empty outputs, then `cargo clippy --target aarch64-apple-darwin`.
- **Windows ARM64** builds, not tested on a device.

## User data and installers

- Settings: imported from the Electron app's file on the first start.
- Sign-in: people sign in again once (see above).
- Windows: the Electron app was a Squirrel install under
  `%LOCALAPPDATA%\zrzur_desktop`. The Tauri app installs with NSIS for the
  current user. The old app is not removed by itself: the installer finds it
  and offers to uninstall it (its data in `%APPDATA%\Zrzur` stays unless the
  person removes it). To do.
- The Electron updater cannot install Tauri updates. It is off in every
  release anyway, so no one gets stuck: people install the Tauri app once.

## Updates

Tauri's updater with signed update files. Two feeds, stable and beta, on
`zrzur.com`. The signing key is created by the owner and kept as a GitHub
secret; it is never in the repository. To do.

## Open questions for the owner

1. Linux calls: Flatpak with a WebRTC-enabled WebKit, a native media engine,
   or text-only on Linux for now?
2. Bundled web page (needs the backend to accept the app's origin) or the
   address as today?
3. The updater signing key and the update feed location.
4. Code signing (Windows certificate, Apple Developer ID).

## Preview build (beside the Electron app)

`ZRZUR_PREVIEW=1 pnpm tauri build --config src-tauri/tauri.preview.conf.json`
builds the preview (`src/identity.rs`): named **Zrzur** like the released
app (program `zrzur.exe`, installed in `%LOCALAPPDATA%\Zrzur`), but with
its own identifier `cc.zrzur.ZrzurPreview`, settings folder
`%APPDATA%\Zrzur Preview`, notification id, single-instance lock and link
scheme `zrzur-preview://`, and an NSIS installer without the hook that
offers to remove the Electron app. It runs next to the released Electron
Zrzur (`%LOCALAPPDATA%\zrzur_desktop`), which keeps `zrzur://` and its
settings; the Start menu and desktop shortcut `Zrzur` now open the Tauri
app. Sign-in is separate (another web engine).

## Game overlay

- A see-through window, never focused, clicks pass through, not in the
  taskbar or Alt-Tab, top-most (`WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW |
  WS_EX_TRANSPARENT`, DWM border and round corners off). Nothing is
  injected into games: anti-cheat has nothing to object to. Borderless and
  windowed games show it; exclusive full screen covers it (as for every
  overlay that does not inject).
- Shown only while you are in a call with someone else, and only when a
  window of another app covers its whole screen (a game), or always over
  other apps if chosen. Hidden while Zrzur itself is in front.
- The window and its web view exist only while there is a call to show;
  they are destroyed when the call ends (no memory used otherwise). It
  shares the main web view's browser process (same switches, required by
  WebView2).
- The page reports the call with `native.overlay.update(call | null)`
  (bridge: identical calls dropped, at most one every 100 ms). The app
  cleans it: 25 people, 48-character names, control characters removed,
  `https://` pictures only.
- Tested 2026-12-05 (Windows 11, debug preview build): window made on the
  first call, shown over Notepad with "over other apps", hidden while Zrzur
  is in front, speaking ring, muted and deafened marks, Arabic name, window
  destroyed on `update(null)`. Not yet tested: a real game, a real call
  through the web branch, several screens.
- **Message notifications over a game** (2026-12-06; Windows 11 keeps its
  own notifications quiet while a game is in front): every notification
  the page makes (`Notification`, bridge) also goes to the overlay
  (`op: "notice"`), which shows it only when a full-screen app is in front
  and Zrzur is not, as a card in the overlay's corner for 6 s (newest 3,
  with a shrinking time bar), with or without a call. Texts cut to 80/180
  characters, `https://` pictures only, the id is the app's. Tray › Game
  overlay › Message notifications turns it off (`overlayNotices`, on by
  default). The preview shows a sample message too. Tested in the
  installed app: a borderless full-screen window in front, a page
  notification, the card drawn in the corner (screen capture).
- The overlay's look: mute and deafen as a small mark on the picture's
  corner, "LIVE" for screen sharing, rows and cards slide in (none with
  reduced motion), the picture's letter skips "@" and other signs.
