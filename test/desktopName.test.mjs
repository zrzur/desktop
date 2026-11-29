import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

import { linuxDesktopName } from "../src/native/desktopName.ts";

// Owner, 2026-11-29: on Linux the app always called itself zrzur-desktop;
// in Flatpak and AppImage its entry is cc.zrzur.ZrzurDesktop, so its
// notifications had no icon and the launcher's count went nowhere.
test("each package's own desktop entry", () => {
  assert.equal(
    linuxDesktopName({ FLATPAK_ID: "cc.zrzur.ZrzurDesktop" }),
    "cc.zrzur.ZrzurDesktop.desktop",
  );
  assert.equal(
    linuxDesktopName({ APPIMAGE: "/home/a/Zrzur.AppImage" }),
    "cc.zrzur.ZrzurDesktop.desktop",
  );
  assert.equal(linuxDesktopName({}), "zrzur-desktop.desktop");
});

test("the entries shipped carry those names", () => {
  const forge = readFileSync("forge.config.ts", "utf8");
  // Flatpak's id, and the Debian package named after the program
  assert.match(forge, /id: "cc\.zrzur\.ZrzurDesktop"/);
  assert.match(forge, /execName: "zrzur-desktop"/);
  // the AppImage ships the cc.zrzur entry and an icon file of its name
  const appimage = readFileSync(".github/build/appimage/make-appimage.sh", "utf8");
  assert.match(appimage, /cc\.zrzur\.ZrzurDesktop\.desktop/);
  assert.match(appimage, /AppDir\/cc\.zrzur\.ZrzurDesktop\.svg/);
  const entry = readFileSync("cc.zrzur.ZrzurDesktop.desktop", "utf8");
  assert.match(entry, /^Icon=cc\.zrzur\.ZrzurDesktop$/m);
});
