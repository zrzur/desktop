import { app, ipcMain, nativeImage } from "electron";

import { fromApp } from "./ipcGuard";
import { shellLanguage } from "./locale";
import { shellString } from "./startup/startupStrings";
import { mainWindow } from "./window";

/**
 * The unread count on the app's icon. This file was never loaded (nothing
 * imported it) and its Windows images did not exist, so no system showed a
 * count (owner, 2026-11-29). Now:
 * - macOS: the number on the Dock icon
 * - Linux: the launcher's count (GNOME/KDE docks, Unity)
 * - Windows: Zrzur's pink dot on the taskbar button, the count read out
 */

/** Zrzur's pink dot, 32 × 32, white edge for any taskbar colour */
const DOT =
  "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAACAAAAAgCAYAAABzenr0AAAAlUlEQVR42u2X0QnAIAwFXaPgbt3NVbJIN0l/W4mGWE1ewQf+eodKTFL6U5i5sJ4yG5p5PPkrnOodr+PsLiE0CjeBNZFhuBXcE3GHmyWedz4LLkiQ+tpnwwWJ7HL0pqtYDa8lmhXOS+BVMb3gzVPYAltgCyAIxBai8FKM8hnFfsfhDQlESwbRlEK05RCDCcRoBjGcrs4NZi8A/SsVkj8AAAAASUVORK5CYII=";

let dot: Electron.NativeImage | undefined;

export function setBadgeCount(count: number) {
  const n = Math.max(0, count);
  switch (process.platform) {
    case "darwin":
      app.dock?.setBadge(n === 0 ? "" : n > 99 ? "99+" : String(n));
      break;
    case "linux":
      app.setBadgeCount(n);
      break;
    case "win32": {
      if (!mainWindow || mainWindow.isDestroyed()) return;
      if (n === 0) {
        mainWindow.setOverlayIcon(
          null,
          shellString(shellLanguage(), "badgeNone"),
        );
        break;
      }
      dot ??= nativeImage.createFromDataURL(DOT);
      mainWindow.setOverlayIcon(
        dot,
        shellString(shellLanguage(), "badgeCount").replace("{n}", String(n)),
      );
      break;
    }
  }
}

ipcMain.on("setBadgeCount", (event, count: unknown) => {
  // only the app's window, and only a whole count
  if (
    !fromApp(event) ||
    typeof count !== "number" ||
    !Number.isInteger(count) ||
    count < 0 ||
    count > 100000
  )
    return;
  setBadgeCount(count);
});
