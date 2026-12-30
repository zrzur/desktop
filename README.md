<!-- zrzur-publication -->
<p align="center">
  <a href="https://zrzur.com/download"><img src="https://zrzur.com/brand/favicon.svg" alt="Zrzur" width="96"></a>
</p>

<h1 align="center">Zrzur Desktop</h1>

<p align="center">The Zrzur app for Windows, macOS and Linux, built with Tauri 2.</p>

<p align="center">
  <a href="https://github.com/zrzur/desktop/releases/latest"><img src="https://img.shields.io/github/v/release/zrzur/desktop?label=release" alt="Latest release"></a>
  <a href="./LICENSE"><img src="https://img.shields.io/github/license/zrzur/desktop" alt="License: AGPL-3.0"></a>
  <a href="https://github.com/zrzur/desktop/actions/workflows/ci.yml"><img src="https://github.com/zrzur/desktop/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
  <a href="https://github.com/zrzur/desktop/actions/workflows/source-check.yml"><img src="https://github.com/zrzur/desktop/actions/workflows/source-check.yml/badge.svg?branch=main" alt="Source integrity"></a>
</p>

<p align="center">
  <a href="https://zrzur.com">Website</a> ·
  <a href="https://zrzur.com/download">Download</a> ·
  <a href="https://app.zrzur.com">Open the app</a> ·
  <a href="https://developers.zrzur.com">Developers</a> ·
  <a href="https://github.com/zrzur/desktop/releases">Every release</a> ·
  <a href="https://zrzur.cc/zrzur">Official server</a> ·
  <a href="https://github.com/zrzur">All projects</a>
</p>

> **This is the earlier desktop app.** Since 27.0.0 the Zrzur app for Windows, macOS and Linux lives in [zrzur/native](https://github.com/zrzur/native). Its last version here is 26.5.0. For the newest app go to [zrzur.com/download](https://zrzur.com/download).

## What is this

This repository is the desktop app of [Zrzur](https://zrzur.com), an open-source chat platform for friends and communities. It shows [Zrzur Web](https://github.com/zrzur/web) inside its own window, using the system's web view, and adds what a browser cannot. The app talks to the [backend](https://github.com/zrzur/backend) like every other Zrzur app; the phone app lives in [mobile](https://github.com/zrzur/mobile).

## Features

- Tray icon, system notifications with an unread count, and a taskbar flash for incoming calls
- Screen sharing with Zrzur's own picker, with previews of every screen and window
- Keys that work while a game is in front: push to talk, push to mute, mute and deafen
- Rich presence: games and apps on the same computer can show what you are doing, while you share your activity
- `zrzur://` links from Discover and Designs open the app on that page
- A start-up window and an offline page in the device's language
- Installers for Windows, macOS (Intel and Apple silicon) and Linux

## Download

The versions up to 26.5.0 are on [GitHub Releases](https://github.com/zrzur/desktop/releases), with SHA-256 checksums. Newer versions are in [native](https://github.com/zrzur/native/releases/latest).

- The apps are not code-signed yet: Windows SmartScreen and macOS Gatekeeper ask before the first start.
- There is no automatic update. The app that follows this one is in [native](https://github.com/zrzur/native).
- Voice and video calls do not work on Linux yet, because the Linux system web view (WebKitGTK) has no WebRTC. Text chat does.

## Getting started

Needs Git, Node.js 22.18 or newer, pnpm 11 (`corepack enable`) and Rust 1.88 or newer. On Linux, install the Tauri system packages first:

```bash
sudo apt-get install -y libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev libssl-dev
```

```bash
git clone https://github.com/zrzur/desktop.git
cd desktop
corepack enable
pnpm install --frozen-lockfile
pnpm check
```

### Development

| Command | What it does |
| --- | --- |
| `pnpm dev` | Run the app (builds the bridge script, then `tauri dev`) |
| `pnpm build` | Build the installers for this system (`tauri build`) |
| `pnpm test` | JavaScript tests |
| `pnpm test:rust` | Rust tests |
| `pnpm check` | Type check, lint, tests, `cargo fmt` and `cargo clippy` |

### With a local web app

1. Start the [backend](https://github.com/zrzur/backend) (API on port 14702 in the default local layout).
2. Start [web](https://github.com/zrzur/web) against that API.
3. Start Desktop and point it at the web app (unpackaged builds only):

```bash
ZRZUR_DESKTOP_URL=http://localhost:5173 pnpm dev
```

A blank window means the address cannot be reached.

## What is where

| Folder or file | What it is |
| --- | --- |
| [`src-tauri/`](./src-tauri) | The app itself, in Rust |
| [`src/`](./src) | The small script that connects the web page to the app |
| [`assets/`](./assets) | Icons, the installer picture, and the Linux app entry |
| [`test/`](./test) | Tests |
| [`scripts/`](./scripts) | The list of Rust licences, and the check of published files |
| [`docs/`](./docs) | The move from Electron to Tauri, licences, changes and releases |
| [`.github/`](./.github) | Checks that run on GitHub, how to contribute, and how to report a security problem |
| [`package.json`](./package.json), [`pnpm-workspace.yaml`](./pnpm-workspace.yaml), [`pnpm-lock.yaml`](./pnpm-lock.yaml) | The packages and their exact versions |
| [`eslint.config.mjs`](./eslint.config.mjs), [`.prettierrc`](./.prettierrc), [`tsconfig.json`](./tsconfig.json), [`vite.bridge.config.ts`](./vite.bridge.config.ts) | Settings of the JavaScript tools |
| [`RELEASE.json`](./RELEASE.json) | The version of this source |
| [`PUBLIC_SOURCE_MANIFEST.json`](./PUBLIC_SOURCE_MANIFEST.json) | The list of reviewed files; `scripts/publication_guard.py` checks it |
| [`CHANGELOG.md`](./CHANGELOG.md) | What changed in every version |
| [`LICENSE`](./LICENSE), [`NOTICE`](./NOTICE) | The licence, and where the code comes from |

### Good to know

- Tauri 2: a Rust core in [`src-tauri/`](./src-tauri) and a small bridge script in [`src/bridge/`](./src/bridge) that gives the page `window.native`
- App ID: `cc.zrzur.ZrzurDesktop`
- Installers: Windows (NSIS setup and MSI), macOS (dmg, Intel and Apple silicon), Linux (deb, rpm and AppImage)
- Moving from Electron to Tauri: [docs/MIGRATION-TAURI.md](./docs/MIGRATION-TAURI.md)

## Releases and changelog

- What changed: [CHANGELOG.md](./CHANGELOG.md). Installers and release notes: [GitHub Releases](https://github.com/zrzur/desktop/releases).
- Zrzur products share one version in the form **YY.M.N**: the year (`26` is 2026), the release line within that year, and the release in that line. For example `26.4.0`. Pre-releases add `-beta.N`. Tags are `v` plus the version, such as `v26.4.0`.
- The current version is in [`package.json`](./package.json) and [`RELEASE.json`](./RELEASE.json). [ZRZUR_RELEASE.md](./docs/ZRZUR_RELEASE.md) lists the components of the release and its known limits.
- `main` is the released version; `beta` is what comes next. Installers are built in CI by the [Desktop builds](https://github.com/zrzur/desktop/actions/workflows/desktop-builds.yml) workflow.

## Contributing

Read [CONTRIBUTING.md](./.github/CONTRIBUTING.md) first. Open pull requests into `beta`, keep changes focused and keep the attribution. This project follows the [Code of Conduct](https://github.com/zrzur/.github/blob/main/CODE_OF_CONDUCT.md).

## Security

Do not open a public issue for a security problem. Follow [SECURITY.md](./.github/SECURITY.md).

## License

Zrzur is an independent chat platform based on the open-source Stoat software (formerly Revolt), licensed under the AGPL, version 3 only (the upstream code grants no later versions). Zrzur is not affiliated with Stoat, stoat.chat or Revolt Platforms Ltd. Please do not report Zrzur issues to the Stoat team.

- Licence: AGPL-3.0-only, see [LICENSE](./LICENSE).
- Upstream: [stoatchat/for-desktop](https://github.com/stoatchat/for-desktop), basis tag `v1.5.4`.
- Notices and changes: [NOTICE](./NOTICE), [MODIFICATIONS.md](./docs/MODIFICATIONS.md), [THIRD-PARTY-LICENSES.md](./docs/THIRD-PARTY-LICENSES.md).

## Links

- Website: https://zrzur.com
- Download: https://zrzur.com/download
- Web app: https://app.zrzur.com
- Developers: https://developers.zrzur.com
- Official server: https://zrzur.cc/zrzur
- Other repositories: [backend](https://github.com/zrzur/backend) · [web](https://github.com/zrzur/web) · [mobile](https://github.com/zrzur/mobile) · [voice](https://github.com/zrzur/voice) · [sdk-js](https://github.com/zrzur/sdk-js) · [self-hosted](https://github.com/zrzur/self-hosted) · [website](https://github.com/zrzur/website)
