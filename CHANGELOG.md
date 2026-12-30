# Changelog

All notable changes to Zrzur Desktop are listed here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Versions follow the Zrzur product scheme `YY.M.N` described in the [README](./README.md#releases-and-changelog); installers and release notes are on [GitHub Releases](https://github.com/zrzur/desktop/releases).

## [Unreleased]

### Changed

- The repository's front page is shorter and its README says what is where: documents are in `docs/`, how to contribute and the security policy in `.github/`, the Linux app entry in `assets/linux`. Unused files of the original project are gone (release-please, Nix, mise tasks of the Electron app, `.vscode`).

## [26.5.0] - 2026-12-12

### Added

- Invites to play and Ask to Join: when a game you play through Zrzur's presence connection can take people in, friends can join it from an invite or a request you accept. Zrzur hands the game its join information, or starts a Steam game from its list of games and hands it over when the game connects. Other games open in voice, and you join through the game's friends list. The join secret stays in the app and the game, never in a message. This has not yet been tried with a real game.
- Game overlay v2 (Windows): press Shift+` over a game to open the overlay. The screen dims, and a bar offers mute, deafen, camera, screen share, chat, open in Zrzur and leave. Widgets for voice (with a volume slider for each person), notifications, video, streams, activity and the call's chat can be dragged, pinned, resized and faded. Cameras and shared screens show as small stills, only while a widget shows them. New messages show for a few seconds while a game is in front. Esc, the key again or a click outside gives the game its focus back. Seven languages.

### Fixed

- Windows notifications show the current red Zrzur logo: the icon file is named by its content, so Windows reads a new logo.
- A development build pointed at a local web client (`--force-server`, `ZRZUR_DESKTOP_URL`) no longer stays on "Zrzur is not reachable". Release builds still refuse loopback addresses.

## [26.4.1] - 2026-12-10

### Fixed

- macOS: the three window buttons sit inside the title bar again. They were on the window's top edge, half outside it.

## [26.4.0] - 2026-12-09

### Changed

- The app runs on Tauri 2 with a Rust core instead of Electron, built and tested first as **Zrzur Preview**, which installs beside the current app without touching it. Same web app and features: tray, badge, notifications, links, screen sharing with Zrzur's own picker, computer sound, game keys and activity sharing.

### Added

- Game overlay (Windows): who is in your call and who is speaking, in a corner over a game; clicks go through it. Tray › Game overlay, or Settings › Desktop: on or off, also over other apps, only who is speaking, the corner, and a preview. It is off until you turn it on, then shows only who is speaking, each as a name with no box behind it. The overlay no longer keeps people after you leave or after the page reloads, and never makes a second hidden window.

### Fixed

- Full screen on a shared screen or a video (Windows) fills the whole screen. The window kept its size, so the picture sat small in a corner, the rest was black and the call looked frozen.
- Screen sharing (Windows) can run at up to 120 FPS for servers at level 3; it was held at 60.
- Right-clicking a picture opens no browser menu, and the menu for text, links and fields has no browser submenus.
- A failed update is logged on one line. ([#44](https://github.com/zrzur/desktop/pull/44))

### Security

- The update-signing and macOS signing keys are only available to builds from the main branch and release tags.
- Build tools (Electron Forge, its makers and ESLint) use patched dependency releases. ([#44](https://github.com/zrzur/desktop/pull/44))
- A download can no longer replace an existing file in your Downloads folder when many files share its name.

## [26.3.3] - 2026-11-29

- Notifications: Zrzur's own on Windows, an unread count on every system, a click that brings the window back; on Linux the app goes by its package's desktop entry.
- Installers: a branded macOS disk image, an rpm for Fedora, Flatpak and AppImage, all built in CI.

## [26.3.2] - 2026-11-28

Screen sharing on macOS: Zrzur's own picker whenever the app may record the screen, so a slow choice no longer ends in "Timeout starting video source"; the system picker stays the fallback. Only the app's own window can use the native bridge, safer links, the window opens 1280x720 centred (never off screen) with a real macOS menu, start-up timing in the log, autostart shows its real state, and the microphone, camera and audio-capture permission texts.

## [26.3.0] - 2026-11-25

The official release of everything tested in 26.3.0-beta.1 to 26.3.0-beta.9. The Dependabot update of 27 packages (Electron 45, Forge 8, TypeScript 7, Vite 8, ESLint 10, electron-store 12) is taken back out of this release: it broke the build and lint, and needs its own tested upgrade.

### Activity: real pictures, official pages, browsers off by default (2026-11-25, owner's report)

* **Every program on Zrzur's list has its official page, and 84 of 88 a real picture**, each with its source recorded next to it in `detectable.json` (`iconSource`): Steam games use their Steam library art by app id; every other game and app its bare logo with a transparent background (a Wikimedia Commons logo with its licence, or the maker's own transparent site icon), never an App Store tile. Names and pictures are used only to say which program it is. World of Warcraft, EA SPORTS FC, Honkai: Star Rail and Mobile Legends have no bare logo yet and show a letter.
* What others see of a running program now carries that picture (`large_image`) and its official page as one link (`buttons`, labelled with the site's name, e.g. `store.steampowered.com`). The server shows every outside picture through Zrzur's image proxy, so nobody's browser asks Steam, Apple or Wikimedia. An app's own report without a picture borrows the list's picture.
* **A renamed entry sends no picture and no link**, and neither does a program you added: a new name never gives away what it hides.
* **Browsers are off until you turn them on** (Chrome, Edge, Firefox, Brave, Opera): many people do not want their browser shown. One tap in Settings → Activity turns one on; that choice is kept, and a choice equal to the default is not stored.
* The settings page gets each entry's picture, page and browser flag, and a new `window.native.activity.icons()` gives the system's own icons (Electron `app.getFileIcon`, as PNG data URLs) of programs you added and apps that reported. These icons stay on this computer; they are never sent.

* The app tells the page which system it runs on (`window.native.platform`: `darwin`, `win32` or `linux`), so the keyboard shortcuts follow the macOS, Windows or Linux set.

### Rich presence (behind the server's `features.rich_presence`, off by default)

* What you are doing right now, for the web app to pass to the server. Runs only while the page says the person shares their activity (`window.native.activity.setSharing`); off, nothing is scanned and no pipe or port is open.
* **Programs running:** the process list every 15 seconds at most (on Windows one PowerShell kept open while scanning answers `Get-Process` in about 0.2 s, where `tasklist` took 6 to 25 s on a busy computer; `ps` on macOS, `/proc` on Linux; no admin rights, no special permission), matched against Zrzur's own list `src/native/activity/detectable.json` (56 games and 32 apps, written for Zrzur; games show "Playing", apps "Using", Spotify "Listening", VLC "Watching"). A match needs the executable name and a part of its path, so a renamed program does not pass for a game; on Windows the path is asked once per new matching process. Only the program's name is passed on, never window titles, tabs or files. The person can turn any entry off, rename it, and add a running program (kept with its folder).
* **Local RPC for apps and games:** the common presence protocol (8-byte header, JSON; handshake, `SET_ACTIVITY`, ping, close) on the named pipes `zrzur-ipc-0..9` (Windows) or sockets of that name in the runtime folder (macOS, Linux). Frames over 64 KiB, unknown opcodes and anything before the handshake close the connection; at most 16 connections. Apps never learn who is signed in (the `READY` answer carries a placeholder). Picture keys that are not `https://` addresses are dropped. Opt-in: also the common `discord-ipc-N` name, only when no other app answers on it.
* **Browser extension:** a WebSocket on 127.0.0.1 (ports 48653-48655) for the Zrzur browser extension only: the `Origin` must be a browser-extension origin, a new extension needs the six-digit code shown in settings (five minutes), afterwards only the paired origin is accepted; the `Host` must be loopback. Hand-written RFC 6455 framing (no new dependency): unmasked, binary and oversized frames are refused.
* The person sees every app that set an activity and can block or forget it. Stored on this computer only: entries turned off or renamed, programs added, blocked apps, the paired extension. No history of what ran when.
* Tested on Windows only; the macOS and Linux paths are covered by unit tests of their parsers, not on a real machine.
* Legal check (RP-03, RP-06): a new app is held until the person picks Show or Block (a notification and the Connected apps row ask once; programs on Zrzur's own list and the paired browser extension are not asked). The common-name pipe closes as soon as the other chat app runs, also when it starts after Zrzur (checked every 15 seconds), and opens again only after it is gone; a socket file of another app's name is never removed. The `READY` answer on Zrzur's own pipe carries only the version; the fuller placeholder stays on the common pipe for interop.
* Security review: texts follow the server's rule (control, line and paragraph separators and format characters such as bidi overrides and zero-width spaces are removed; the zero-width joiner and non-joiner stay), also for the browser extension's site names. Only the main window's top frame may call the activity bridge. Blocked apps are never dropped from the list or forgotten; `zrzur` and `zrzur-browser-extension` are reserved ids; the program path is kept next to an app. Unix sockets are made 0600 and prefer `XDG_RUNTIME_DIR`. An app's own id travels as `application_id`, so Trust & Safety can stop it.

## [26.2.0] - 2026-11-20

* Start-up window: the app opens with a small upright window (320 × 380) that says what is happening, in the device's language (Arabic, English, German, French, Spanish, Turkish or Russian; English otherwise): checking for an update, downloading it (the bar and percentage are the bytes received, with megabytes beside them), installing, opening. With no network it says so and opens the app; when an update fails it says so in plain words, keeps the technical part under "Details", offers "Try again" and "Open Zrzur", and opens the app by itself after ten seconds. The app's main window is no longer shown empty: it appears when its page has painted.
* Updates (Windows): the app reads the feed's `RELEASES` itself, downloads the newest full package, checks its size and SHA-1, and hands the local folder to Squirrel to install; nothing is installed that does not match the list. Still off unless `ZRZUR_ENABLE_UPDATES=1` and a Zrzur HTTPS feed are set: no feed is built in. The background check of `update-electron-app` and its English notification are no longer used. A source run may test against `http://127.0.0.1` (never an installed app).
* Faster start: the app page is loaded once instead of twice (the settings the page needs are handed over before its first script, which the second load used to work around).
* When Zrzur cannot be reached (no network, the site is down, a gateway error such as 502 or 503), the app window shows Zrzur's own page in the person's language instead of a browser error or an empty window, asks again by itself (after 2, 3, 5, 10, 20 and then every 30 seconds, without reloading the window) and opens the app the moment the address answers. "Try now" asks at once (`window.native.retryLoad`, app window only).
* First install on Windows: the installer shows the Zrzur logo with its glide motion on the app's ground (`assets/desktop/install.gif`, rendered from the delivered logo file) instead of the packaging tool's stock animation, at the same size and place as the start-up window that follows it.
* Tray menu and the spelling menu's "Add to dictionary" follow the device language (the same seven).

## [26.1.0-beta.3] - 2026-11-16

* Fixed: closing the screen share picker without choosing showed "A JavaScript error occurred in the main process" ("Video was requested, but no video stream was provided"). Electron 44 refuses a request only with `null`; the app answered with an empty object. Every refusal (picker closed, another request replacing it, a frame of another site, the system list failing) now answers `null`, and the answer is given once and never throws in the main process.
* Incoming calls flash the taskbar button until the window is used or the ringing stops (`window.native.callAttention`, app window only).
* Screen share picker: every screen and window comes with a small preview picture; an app icon or preview the system could not read is left out instead of being sent as a broken image; screens are numbered so the app can name them in the person's language (the system's own name, such as "Gesamter Bildschirm", is no longer shown).
* Settings that need a restart (title bar, hardware acceleration) can restart the app from the Desktop settings page (`window.native.relaunch`, app window only).
* Keys that work in games: push to talk and push to mute (hold), mute and deafen (press) are heard while a game or any other app is in front, with keyboard keys, combinations, a modifier alone and mouse side buttons. The key is only observed, so the game still gets it. The listener is its own small process that runs only while the app window holds binds (during a call, or the key test in voice settings) and reports nothing but those binds going down and up. New dependency: `uiohook-napi` 1.5.5 (MIT; contains libuiohook, LGPL-3.0), prebuilt, nothing compiled on install. The older Ctrl/Cmd+Shift toggle stays as the fallback where the listener cannot run.
* Talk from other apps: when the person turns it on, during a push-to-talk call the app holds Ctrl/Cmd+Shift with the push-to-talk key as a global toggle (Electron sees no key release outside the window, so true hold needs a native keyboard hook). Only the app window's top frame may ask for it; editing and navigation combinations are never taken; it is freed on leaving the call, reload, crash, close and quit.
* The app, tray and installer icons use the laughing face (version B) of the logo.
* Rebranded to Zrzur (`cc.zrzur.ZrzurDesktop`), loads only approved Zrzur addresses.
* Discord Rich Presence is off until Zrzur has its own Discord application ID.
* About panel and tray menu ("About Zrzur", "Source code") link to the source of the running build; the package ships `THIRD-PARTY-NOTICES.txt`.
* `zrzur://` links (from discover.zrzur.com and designs.zrzur.com) open the app on that server or design; only Discover, Designs, invite, server, channel and bot pages can be opened this way.

## [26.1.0-beta.2] - 2026-11-15

* Linking Steam, Twitch, GitHub or Battle.net (Settings → Connections) works in the app: the service's sign-in opens in a separate window (sandboxed, no preload, an in-memory session of its own), and Zrzur's return page finishes the link in the main window. Before, the window guard blocked the sign-in page without a word and Connect did nothing. Every other address stays blocked.

## Upstream history (Stoat)

The entries below come from the upstream Stoat for Desktop project (formerly Revolt) before the fork. They are kept as they were.

## [1.5.4](https://github.com/stoatchat/for-desktop/compare/v1.5.3...v1.5.4) (2026-09-15)


### Bug Fixes

* Ensure that autolaunch is configured ([#294](https://github.com/stoatchat/for-desktop/issues/294)) ([c1df8a7](https://github.com/stoatchat/for-desktop/commit/c1df8a7afece95623992e3eaeaa5508437bdda7f))
* Remove tmpdir env as it's not needed anymore ([#295](https://github.com/stoatchat/for-desktop/issues/295)) ([68cfeb5](https://github.com/stoatchat/for-desktop/commit/68cfeb5c8e802fc30c5dc774b617b3371811753d))
* Update to electron 44 and fix flatpak icon ([#312](https://github.com/stoatchat/for-desktop/issues/312)) ([383d9f3](https://github.com/stoatchat/for-desktop/commit/383d9f3e53a3cc124014d4233cbfb638ed1dd3ae))

## [1.5.3](https://github.com/stoatchat/for-desktop/compare/v1.5.2...v1.5.3) (2026-08-19)


### Bug Fixes

* Add temp appimage workflow, fix some ci/cd bugs ([#285](https://github.com/stoatchat/for-desktop/issues/285)) ([b6b90c4](https://github.com/stoatchat/for-desktop/commit/b6b90c4304706f480fd98cb7e3ed8c4cfe0c6b5d))


### Reverts

* Add Mic and Webcam Entitlements ([#259](https://github.com/stoatchat/for-desktop/issues/259)) ([#283](https://github.com/stoatchat/for-desktop/issues/283)) ([644f076](https://github.com/stoatchat/for-desktop/commit/644f0765b4d2f83656ea0868f4898091ca9f6442))

## [1.5.2](https://github.com/stoatchat/for-desktop/compare/v1.5.1...v1.5.2) (2026-08-17)


### Bug Fixes

* Remove node-pipewire submodule and actually package native dep ([#280](https://github.com/stoatchat/for-desktop/issues/280)) ([09f1bc0](https://github.com/stoatchat/for-desktop/commit/09f1bc06b602fd64ee560a1dd42db8f5dafd3f96))

## [1.5.1](https://github.com/stoatchat/for-desktop/compare/v1.5.0...v1.5.1) (2026-08-16)


### Bug Fixes

* Release please failed to add a remote ([#275](https://github.com/stoatchat/for-desktop/issues/275)) ([dc3762c](https://github.com/stoatchat/for-desktop/commit/dc3762c1344a41658fc298dbe328ba641859130e))
* Release please failed to add a remote and used wrong matrix ([dc3762c](https://github.com/stoatchat/for-desktop/commit/dc3762c1344a41658fc298dbe328ba641859130e))
* upload appimage zsyncs too ([#279](https://github.com/stoatchat/for-desktop/issues/279)) ([63794c7](https://github.com/stoatchat/for-desktop/commit/63794c722bec9e0fba93afadd85ec989d625693b))

## [1.5.0](https://github.com/stoatchat/for-desktop/compare/v1.4.2...v1.5.0) (2026-08-16)


### Features

* Add a virtual microphone for audio streaming on linux ([#266](https://github.com/stoatchat/for-desktop/issues/266)) ([e5dc6ee](https://github.com/stoatchat/for-desktop/commit/e5dc6ee4fc65286581c65873a42147f8a017cf81))
* Add AppImage build flow to release ([#271](https://github.com/stoatchat/for-desktop/issues/271)) ([1fbd6f7](https://github.com/stoatchat/for-desktop/commit/1fbd6f7dfb48363effc64948a133461cffd97b3b))
* Add flatpak build to release-please and update flatpak ([#228](https://github.com/stoatchat/for-desktop/issues/228)) ([c557333](https://github.com/stoatchat/for-desktop/commit/c5573330a93927b60aa404561069c20d06dd48b4))
* Add Mic and Webcam Entitlements for MacOS ([85cbaaf](https://github.com/stoatchat/for-desktop/commit/85cbaaffa5a602cffa0fdedf50a00ec8b03911eb))


### Bug Fixes

* Add Mic and Webcam Entitlements ([#259](https://github.com/stoatchat/for-desktop/issues/259)) ([85cbaaf](https://github.com/stoatchat/for-desktop/commit/85cbaaffa5a602cffa0fdedf50a00ec8b03911eb))
* Add this missing ' ([#274](https://github.com/stoatchat/for-desktop/issues/274)) ([f7223bc](https://github.com/stoatchat/for-desktop/commit/f7223bcddbbbcb9a7b84edbfbacf3a920759083d))
* skip maximise if starting to tray ([#183](https://github.com/stoatchat/for-desktop/issues/183)) ([8192855](https://github.com/stoatchat/for-desktop/commit/8192855a04dae4f61b571fdbc2953073d4a1db4e))
* Update electron to remove stream echo on windows and mac ([e5dc6ee](https://github.com/stoatchat/for-desktop/commit/e5dc6ee4fc65286581c65873a42147f8a017cf81))
* Use liquid glass icon on MacOS ([#258](https://github.com/stoatchat/for-desktop/issues/258)) ([9e1df87](https://github.com/stoatchat/for-desktop/commit/9e1df87a4ee1604b0bfd143ce4507ea2f0e37e63))
* What if we just reloaded every startup, would that kill cache? ([#269](https://github.com/stoatchat/for-desktop/issues/269)) ([f79b113](https://github.com/stoatchat/for-desktop/commit/f79b113da1b6581332c4ef9dfb58018f668a6366))

## [1.4.2](https://github.com/stoatchat/for-desktop/compare/v1.4.1...v1.4.2) (2026-07-17)


### Bug Fixes

* Don't send audio as undefined and instead omit it ([#241](https://github.com/stoatchat/for-desktop/issues/241)) ([dc20b6e](https://github.com/stoatchat/for-desktop/commit/dc20b6e232e184ce1053cfdc7b83550e69ea285a))

## [1.4.1](https://github.com/stoatchat/for-desktop/compare/v1.4.0...v1.4.1) (2026-07-16)


### Bug Fixes

* Do not enable autostart on first launch ([#237](https://github.com/stoatchat/for-desktop/issues/237)) ([e00f3a8](https://github.com/stoatchat/for-desktop/commit/e00f3a860c566ea1e8287573144c2e081d243664))
* make electron use loopback instead of loopbackwithmute ([#236](https://github.com/stoatchat/for-desktop/issues/236)) ([1940938](https://github.com/stoatchat/for-desktop/commit/1940938850d9bf7d4821554dc2dbde96a9f94b8c))

## [1.4.0](https://github.com/stoatchat/for-desktop/compare/v1.3.0...v1.4.0) (2026-06-16)


### Features

* enable screen sharing and integrate screen picker ([#207](https://github.com/stoatchat/for-desktop/issues/207)) ([c9d59ee](https://github.com/stoatchat/for-desktop/commit/c9d59ee044724cec86bc6a286ef1e34accf8c560))


### Bug Fixes

* **flatpak:** change screenshot path into an url in the metainfo file ([#195](https://github.com/stoatchat/for-desktop/issues/195)) ([74c941e](https://github.com/stoatchat/for-desktop/commit/74c941e5b83cd14ddecb74150d5a1d08c143278b))

## [1.3.0](https://github.com/stoatchat/for-desktop/compare/v1.2.0...v1.3.0) (2026-02-18)


### Features

* minimise-to-tray-on-startup ([#126](https://github.com/stoatchat/for-desktop/issues/126)) ([8284117](https://github.com/stoatchat/for-desktop/commit/8284117e76c0fcff4091de3ef623014e4594a593))
* Reload/Refresh shortcut ([#119](https://github.com/stoatchat/for-desktop/issues/119)) ([2e99b19](https://github.com/stoatchat/for-desktop/commit/2e99b19353fbd45d9fdf1d148bae3a8a19c788ed))


### Bug Fixes

* Add common zoom-reset shortcut. ([#112](https://github.com/stoatchat/for-desktop/issues/112)) ([def29f9](https://github.com/stoatchat/for-desktop/commit/def29f9b3c1205944aab58beb8000815d41633b5))
* allow CTRL+"+" to also zoom in. ([#108](https://github.com/stoatchat/for-desktop/issues/108)) ([2b962c5](https://github.com/stoatchat/for-desktop/commit/2b962c5d066787601223368ee7dcc1e46a345b8a))
* App-maximized-2nd-monitor ([897d706](https://github.com/stoatchat/for-desktop/commit/897d706983a347938a2fb42ba8e58e40794bba13))
* don't re-enable abutostart ([63b9ea8](https://github.com/stoatchat/for-desktop/commit/63b9ea818a9f32ca8535948e18752726c0f50a12))
* firstLaunch = false after initial setup ([#131](https://github.com/stoatchat/for-desktop/issues/131)) ([63b9ea8](https://github.com/stoatchat/for-desktop/commit/63b9ea818a9f32ca8535948e18752726c0f50a12))
* flatpak icons not building correctly and wayland support ([#132](https://github.com/stoatchat/for-desktop/issues/132)) ([ffe17ec](https://github.com/stoatchat/for-desktop/commit/ffe17ec2c54fca6967435b8a4ada7fa8d4da7b33))
* replace default dialog with notification ([#98](https://github.com/stoatchat/for-desktop/issues/98)) ([7d2f296](https://github.com/stoatchat/for-desktop/commit/7d2f296ca72bbd7ad694c66a917d47067f883fc5))
* toggle window visibility on tray click instead of always showing ([#103](https://github.com/stoatchat/for-desktop/issues/103)) ([742a95f](https://github.com/stoatchat/for-desktop/commit/742a95f3cb820c5b5398c815b7b45017b6b06053))
* try to restore maximised windows to correct display ([#92](https://github.com/stoatchat/for-desktop/issues/92)) ([897d706](https://github.com/stoatchat/for-desktop/commit/897d706983a347938a2fb42ba8e58e40794bba13))
* use template icon for macOS tray, use higher res icons for other platforms ([#130](https://github.com/stoatchat/for-desktop/issues/130)) ([58ccb63](https://github.com/stoatchat/for-desktop/commit/58ccb63d23541a03e05a48a37a98f883a2ba0d3f))

## [1.2.0](https://github.com/stoatchat/for-desktop/compare/v1.1.12...v1.2.0) (2026-02-14)


### Features

* new branding ([#87](https://github.com/stoatchat/for-desktop/issues/87)) ([8910dcb](https://github.com/stoatchat/for-desktop/commit/8910dcba923b55df789c0541b59a6a6321a28768))
* persist and restore window size and position ([#74](https://github.com/stoatchat/for-desktop/issues/74)) ([3bf697d](https://github.com/stoatchat/for-desktop/commit/3bf697d1a9aba739b6954c8469223f51093497cc))


### Bug Fixes

* App Autostart ([#68](https://github.com/stoatchat/for-desktop/issues/68)) ([127d143](https://github.com/stoatchat/for-desktop/commit/127d1430a9c630e0429c9cc50d57ee316a63ebe5))

## [1.1.12](https://github.com/stoatchat/for-desktop/compare/v1.1.11...v1.1.12) (2025-12-29)


### Bug Fixes

* add NixOS compatibility for electron startup ([#23](https://github.com/stoatchat/for-desktop/issues/23)) ([3eb9b8e](https://github.com/stoatchat/for-desktop/commit/3eb9b8e84bf05debf9843b80c468911fd095f4a0))
* correctly load badge count; expose to renderer ([#25](https://github.com/stoatchat/for-desktop/issues/25)) ([6817b55](https://github.com/stoatchat/for-desktop/commit/6817b554e57c5a65b7b4aca7d1cc4e05cd6f01b7))
* event listener accumulation from rpc client ([#26](https://github.com/stoatchat/for-desktop/issues/26)) ([96fa8cc](https://github.com/stoatchat/for-desktop/commit/96fa8cc647029cb53e5d619b94debc6cdfdf32f6))
* **macos:** tray icon size ([5eecab5](https://github.com/stoatchat/for-desktop/commit/5eecab59431cb4966eaa1fc907a8e5c16c813230))
* rpc should define largeImageText ([#21](https://github.com/stoatchat/for-desktop/issues/21)) ([cb373b6](https://github.com/stoatchat/for-desktop/commit/cb373b6dc62630147151039c3711aef74c8c2d88))
* use the correct argument for auto start ([#22](https://github.com/stoatchat/for-desktop/issues/22)) ([532af4a](https://github.com/stoatchat/for-desktop/commit/532af4a680069f72734148b0ccdacec6c435e640)), closes [#20](https://github.com/stoatchat/for-desktop/issues/20)

[Unreleased]: https://github.com/zrzur/desktop/compare/v26.4.0...HEAD
[26.4.0]: https://github.com/zrzur/desktop/releases/tag/v26.4.0
[26.3.3]: https://github.com/zrzur/desktop/releases/tag/v26.3.3
[26.3.2]: https://github.com/zrzur/desktop/releases/tag/v26.3.2
[26.3.0]: https://github.com/zrzur/desktop/releases/tag/v26.3.0
[26.2.0]: https://github.com/zrzur/desktop/releases/tag/v26.2.0
[26.1.0-beta.3]: https://github.com/zrzur/desktop/releases/tag/v26.1.0-beta.3
[26.1.0-beta.2]: https://github.com/zrzur/desktop/releases/tag/v26.1.0-beta.2
