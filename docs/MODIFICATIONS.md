# Modifications

This file records the changes Zrzur made to the upstream software, as required by
section 5(a) of the GNU Affero General Public License. Upstream: stoatchat/for-desktop at
`03b757cf97eb3d9ac0f5d1722ef16aac8bdd1f73` (2026-09-18). Latest summary: 2026-11-07.

Size of the change against that commit, before publication cleaning: 84 files changed, 2483 insertions(+), 701 deletions(-).

- Product identity and application id changed to Zrzur (`cc.zrzur.ZrzurDesktop`), bundled web client, local icons.
- Update feeds and allowed hosts limited to Zrzur; no upstream hosts; publishing targets removed.
- 2026-12: Electron replaced by Tauri 2 with a Rust core (`src-tauri/`) and a TypeScript page bridge (`src/bridge/`); game overlay added; Electron Forge, updater and Node runtime code removed.
- 2026-12-11: game invites (proposal 0031): the presence RPC passes a game's party and join secret on (SUBSCRIBE / ACTIVITY_JOIN), and the app starts a Steam game from its own list of games to join.

Individual files generally carry no upstream header, so this file is the record of changes.
Git history was not carried over; this repository starts with a single initial commit.
