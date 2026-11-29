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
