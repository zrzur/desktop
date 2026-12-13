// The installers people download: one click on Windows, a drag-to-Applications
// window on macOS (proposal 0036). These settings were lost once, in the move
// from Electron to Tauri; this keeps them.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

const read = (path) => readFileSync(new URL(`../${path}`, import.meta.url), "utf8");
const configs = ["src-tauri/tauri.conf.json", "src-tauri/tauri.preview.conf.json"].map((path) => ({
  path,
  config: JSON.parse(read(path)),
}));
const SEVEN = ["English", "Arabic", "German", "French", "Spanish", "Russian", "SimpChinese"];

test("Windows: Zrzur's one-click template, for the current user, in the seven languages", () => {
  for (const { path, config } of configs) {
    const nsis = config.bundle.windows.nsis;
    assert.equal(nsis.template, "./windows/installer.nsi", path);
    assert.equal(nsis.installMode, "currentUser", path);
    assert.deepEqual([...nsis.languages].sort(), [...SEVEN].sort(), path);
  }
});

test("the template installs in one click and opens Zrzur, but not for updates or silent installs", () => {
  const nsi = read("src-tauri/windows/installer.nsi");
  assert.match(nsi, /Function \.onInit\s*\n\s*; Zrzur: one click[^\n]*\n\s*StrCpy \$PassiveMode 1/);
  assert.match(
    nsi,
    /\$\{ElseIfNot\} \$\{Silent\}\s*\n\s*\$\{AndIf\} \$UpdateMode <> 1\s*\n\s*nsis_tauri_utils::RunAsUser/,
  );
  assert.match(nsi, /^ShowInstDetails nevershow$/m);
  // Tauri's updater passes /UPDATE: that path must stay
  assert.match(nsi, /\$\{GetOptions\} \$CMDLINE "\/UPDATE" \$UpdateMode/);
});

test("the old-app question is asked in the seven languages", () => {
  const hooks = read("src-tauri/windows/hooks.nsh");
  for (const id of [1025, 1031, 1036, 1034, 1049, 2052]) {
    assert.match(hooks, new RegExp(`StrCmp \\$LANGUAGE ${id} `), `language ${id}`);
  }
});

test("macOS: the disk image window matches its background art", () => {
  const { dmg } = configs[0].config.bundle.macOS;
  assert.equal(dmg.background, "../assets/desktop/dmg-background.png");
  assert.deepEqual(dmg.windowSize, { width: 660, height: 400 });
  // the glow and the label pills of the art sit under these points
  assert.deepEqual(dmg.appPosition, { x: 170, y: 180 });
  assert.deepEqual(dmg.applicationFolderPosition, { x: 490, y: 180 });
  const png = readFileSync(new URL("../assets/desktop/dmg-background.png", import.meta.url));
  assert.deepEqual([png.readUInt32BE(16), png.readUInt32BE(20)], [660, 400]);
});
