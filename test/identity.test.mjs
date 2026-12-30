import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

// zrzur.com is the product homepage; zrzur.cc only carries invite/share links.
const HOMEPAGE = "https://zrzur.com";
const read = (file) => readFileSync(file, "utf8").trimStart();

test("AppStream metainfo names zrzur.com as the homepage", () => {
  const xml = read("assets/linux/cc.zrzur.ZrzurDesktop.metainfo.xml");
  assert.match(xml, /<url type="homepage">https:\/\/zrzur\.com<\/url>/);
  assert.doesNotMatch(xml, /zrzur\.cc/);
});

test("package.json names zrzur.com as the homepage", () => {
  const pkg = JSON.parse(read("package.json"));
  assert.equal(pkg.homepage, HOMEPAGE);
  assert.equal(pkg.productName, "Zrzur");
  assert.equal(pkg.name, "zrzur-desktop");
});

test("the app keeps the Electron app's identity", () => {
  // the same id keeps the Linux desktop entry, the macOS bundle and the
  // Windows notifications the person already has
  const conf = JSON.parse(read("src-tauri/tauri.conf.json"));
  assert.equal(conf.identifier, "cc.zrzur.ZrzurDesktop");
  assert.equal(conf.productName, "Zrzur");
  assert.equal(conf.mainBinaryName, "zrzur-desktop");
  assert.deepEqual(conf.plugins["deep-link"].desktop.schemes, ["zrzur"]);
});

test("desktop identity carries no retired spelling", () => {
  for (const file of [
    "src-tauri/tauri.conf.json",
    "src-tauri/Cargo.toml",
    "src-tauri/pages/strings.json",
    "assets/linux/cc.zrzur.ZrzurDesktop.desktop",
    "package.json",
  ]) {
    assert.doesNotMatch(read(file), /zarzou?r|zarzoor/i, file);
  }
});
