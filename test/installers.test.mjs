import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { test } from "node:test";

import forge, { DMG_LAYOUT } from "../forge.config.ts";

const maker = (name) => {
  const found = forge.makers.find((m) => m.name === name);
  assert.ok(found, `${name} is configured`);
  return found;
};

// width and height from a PNG's IHDR chunk
function pngSize(file) {
  const buf = readFileSync(file);
  assert.equal(buf.toString("ascii", 1, 4), "PNG", `${file} is a PNG`);
  return { width: buf.readUInt32BE(16), height: buf.readUInt32BE(20) };
}

test("macOS disk image: Zrzur's background, icon and layout", () => {
  const dmg = maker("@electron-forge/maker-dmg");
  assert.deepEqual(dmg.platforms, ["darwin"]);
  const { config } = dmg;

  // the window takes the size of the 1x art; the @2x art is exactly double
  const one = pngSize(config.background);
  const two = pngSize(config.background.replace(/\.png$/, "@2x.png"));
  assert.deepEqual(one, { width: 660, height: 400 });
  assert.deepEqual(two, { width: one.width * 2, height: one.height * 2 });

  assert.ok(config.icon.endsWith("icon.icns") && existsSync(config.icon));
  assert.equal(config.iconSize, DMG_LAYOUT.iconSize);
  assert.equal(config.format, "ULFO");
  // no fixed name: the file stays Zrzur-<version>-<arch>.dmg, the volume Zrzur
  assert.equal(config.name, undefined);

  const contents = config.contents({ appPath: "/tmp/out/Zrzur.app" });
  assert.deepEqual(contents, [
    { x: 170, y: 180, type: "file", path: "/tmp/out/Zrzur.app" },
    { x: 490, y: 180, type: "link", path: "/Applications" },
  ]);
  // both icons, with their labels below, sit wholly inside the window
  for (const { x, y } of contents) {
    const half = DMG_LAYOUT.iconSize / 2;
    assert.ok(x - half >= 0 && x + half <= one.width, `x ${x} inside`);
    assert.ok(y - half >= 0 && y + half + 40 <= one.height, `y ${y} inside`);
  }
});

test("Linux packages share one name, so the app finds its desktop entry", () => {
  const deb = maker("@electron-forge/maker-deb").config.options;
  const rpm = maker("@electron-forge/maker-rpm").config.options;
  // both install zrzur-desktop.desktop (src/native/desktopName.ts)
  for (const opts of [deb, rpm]) {
    assert.equal(opts.name, "zrzur-desktop");
    assert.equal(opts.bin, forge.packagerConfig.executableName);
    assert.equal(opts.productName, "Zrzur");
    assert.ok(existsSync(opts.icon));
  }
  assert.deepEqual(rpm.mimeType, deb.mimeType);
  assert.deepEqual(rpm.categories, deb.categories);
  assert.equal(rpm.license, "AGPL-3.0-only");
});

test("Windows installer keeps its Zrzur icon and loading animation", () => {
  const { config } = maker("@electron-forge/maker-squirrel");
  assert.ok(existsSync(config.setupIcon));
  assert.ok(existsSync(config.loadingGif));
  assert.equal(config.exe, "zrzur-desktop.exe");
});

test("CI builds and keeps the disk image and the rpm", () => {
  const ci = readFileSync(new URL("../.github/workflows/desktop-builds.yml", import.meta.url), "utf8");
  assert.match(ci, /maker-zip,@electron-forge\/maker-dmg/);
  assert.match(ci, /maker-deb,@electron-forge\/maker-rpm/);
  assert.match(ci, /apt-get install -y fakeroot dpkg rpm/);
  for (const ext of ["dmg", "rpm", "deb", "exe", "zip"])
    assert.match(ci, new RegExp(`out/make/\\*\\*/\\*\\.${ext}`), `uploads .${ext}`);
  assert.match(ci, /hdiutil attach "\$dmg"/);
});

test("Flatpak: base app on the runtime's branch, its desktop id, zrzur:// links", () => {
  const flatpak = forge.makers.find((m) => m.name === "flatpak");
  assert.ok(flatpak, "the Flatpak maker is configured");
  const opts = flatpak.configOrConfigFetcher.options;
  // Flathub has no current "stable" branch of the Electron base app
  assert.equal(opts.baseVersion, opts.runtimeVersion);
  // the entry is installed as <id>.desktop (src/native/desktopName.ts)
  assert.equal(opts.id, "cc.zrzur.ZrzurDesktop");
  const deb = maker("@electron-forge/maker-deb").config.options;
  assert.deepEqual(opts.mimeType, deb.mimeType);
});

test("AppImage: its entry, its icon by the entry's name, no dead update feed", () => {
  const dir = new URL("../.github/build/appimage/", import.meta.url);
  const script = readFileSync(new URL("make-appimage.sh", dir), "utf8");
  assert.match(script, /cp -v \.\/cc\.zrzur\.ZrzurDesktop\.desktop \.\/AppDir\//);
  assert.match(script, /\.\/AppDir\/cc\.zrzur\.ZrzurDesktop\.svg/);
  assert.doesNotMatch(script, /^export (UPINFO|ADD_HOOKS)/m);
  const entry = readFileSync(new URL("../cc.zrzur.ZrzurDesktop.desktop", import.meta.url), "utf8");
  assert.match(entry, /^Icon=cc\.zrzur\.ZrzurDesktop$/m);
  assert.match(entry, /^Exec=zrzur-desktop %u$/m);

  const ci = readFileSync(new URL("../.github/workflows/desktop-builds.yml", import.meta.url), "utf8");
  // pinned container and setup action, fed by the Linux build's app folder
  assert.match(ci, /container: ghcr\.io\/pkgforge-dev\/archlinux:v\d{4}\.\d{2}\.\d{2}\n/);
  assert.match(ci, /anylinux-setup-action@[0-9a-f]{40} /);
  assert.match(ci, /name: zrzur-desktop-linux-app-x64/);
  assert.match(ci, /make-appimage\.sh/);
  assert.match(ci, /--targets @electron-forge\/maker-flatpak/);
  assert.match(ci, /out\/make\/\*\*\/\*\.flatpak/);
});
