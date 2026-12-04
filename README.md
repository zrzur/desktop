<!-- zrzur-publication -->
<p align="center">
  <a href="https://zrzur.com/download"><img src="https://zrzur.com/brand/icon-192.png" alt="Zrzur" width="96" height="96"></a>
</p>

<h1 align="center">Zrzur Desktop</h1>

<p align="center">The Zrzur app for Windows, macOS and Linux, built with Electron.</p>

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
  <a href="https://zrzur.cc/zrzur">Official server</a>
</p>

## What is this

This repository is the desktop app of [Zrzur](https://zrzur.com), an open-source chat platform for friends and communities. It shows [Zrzur Web](https://github.com/zrzur/web) inside an Electron window and adds what a browser cannot. The app talks to the [backend](https://github.com/zrzur/backend) like every other Zrzur app; the phone app lives in [mobile](https://github.com/zrzur/mobile).

## Features

- Tray icon, system notifications with an unread count, and a taskbar flash for incoming calls
- Screen sharing with Zrzur's own picker, with previews of every screen and window
- Keys that work while a game is in front: push to talk, push to mute, mute and deafen
- Rich presence: games and apps on the same computer can show what you are doing, while you share your activity
- `zrzur://` links from Discover and Designs open the app on that page
- A start-up window and an offline page in the device's language
- Installers for Windows, macOS (Intel and Apple silicon) and Linux

## Download

Installers for every system are at [zrzur.com/download](https://zrzur.com/download) and on [GitHub Releases](https://github.com/zrzur/desktop/releases), with SHA-256 checksums.

- The apps are not code-signed yet: Windows SmartScreen and macOS Gatekeeper ask before the first start.
- There is no automatic update yet. New versions are downloaded from the same page.
- The Linux app needs the system NSS libraries (`libnss3`).

## Getting started

Needs Git and Node.js 24.

```bash
git clone https://github.com/zrzur/desktop.git
cd desktop
corepack enable
pnpm install --frozen-lockfile
node --test test/*.test.mjs
pnpm package
```

### Development

The repository's tasks run with [mise](https://mise.jdx.dev/), which also installs the pinned tools.

```bash
mise install
mise install:frozen
```

| Task | What it does |
| --- | --- |
| `mise dev` | Run the app |
| `mise build` | Bundle it |
| `mise make` | Build the installers |

### With a local web app

1. Start the [backend](https://github.com/zrzur/backend) (API on port 14702 in the default local layout).
2. Start [web](https://github.com/zrzur/web) against that API.
3. Start Desktop and point it at the web app:

```bash
mise exec -- pnpm start -- --force-server http://localhost:5173
```

A blank window means the address given to `--force-server` cannot be reached.

### Flatpak

```bash
mise exec -- pnpm install:flatpak
mise exec -- pnpm run:flatpak
mise exec -- pnpm run:flatpak --force-server http://localhost:5173
```

### Nix

```bash
nix develop
pnpm package
pnpm run:nix
pnpm run:nix --force-server=http://localhost:5173
```

## What is inside

- Electron with Electron Forge (`forge.config.ts`)
- App ID: `cc.zrzur.ZrzurDesktop`
- Installers: Windows (setup and zip), macOS (dmg and zip, Intel and Apple silicon), Linux (deb, rpm, Flatpak, AppImage and zip)

## Releases and changelog

- What changed: [CHANGELOG.md](./CHANGELOG.md). Installers and release notes: [GitHub Releases](https://github.com/zrzur/desktop/releases).
- Zrzur products share one version in the form **YY.M.N**: the year (`26` is 2026), the release line within that year, and the release in that line. For example `26.3.3`. Pre-releases add `-beta.N`. Tags are `v` plus the version, such as `v26.3.3`.
- The current version is in [`package.json`](./package.json) and [`RELEASE.json`](./RELEASE.json). [ZRZUR_RELEASE.md](./ZRZUR_RELEASE.md) lists the components of the release and its known limits.
- `main` is the released version; `beta` is what comes next. Installers are built in CI by the [Desktop builds](https://github.com/zrzur/desktop/actions/workflows/desktop-builds.yml) workflow.

## Contributing

Read [CONTRIBUTING.md](./CONTRIBUTING.md) first. Open pull requests into `beta`, keep changes focused and keep the attribution. This project follows the [Code of Conduct](./CODE_OF_CONDUCT.md).

## Security

Do not open a public issue for a security problem. Follow [SECURITY.md](./SECURITY.md).

## License

Zrzur is an independent chat platform based on the open-source Stoat software (formerly Revolt), licensed under the AGPL, version 3 only (the upstream code grants no later versions). Zrzur is not affiliated with Stoat, stoat.chat or Revolt Platforms Ltd. Please do not report Zrzur issues to the Stoat team.

- Licence: AGPL-3.0-only, see [LICENSE](./LICENSE).
- Upstream: [stoatchat/for-desktop](https://github.com/stoatchat/for-desktop), basis tag `v1.5.4`.
- Notices and changes: [NOTICE](./NOTICE), [MODIFICATIONS.md](./MODIFICATIONS.md), [THIRD-PARTY-LICENSES.md](./THIRD-PARTY-LICENSES.md).

## Links

- Website: https://zrzur.com
- Download: https://zrzur.com/download
- Web app: https://app.zrzur.com
- Developers: https://developers.zrzur.com
- Official server: https://zrzur.cc/zrzur
- Other repositories: [backend](https://github.com/zrzur/backend) · [web](https://github.com/zrzur/web) · [mobile](https://github.com/zrzur/mobile) · [sdk-js](https://github.com/zrzur/sdk-js) · [self-hosted](https://github.com/zrzur/self-hosted) · [website](https://github.com/zrzur/website)
