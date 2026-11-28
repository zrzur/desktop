import AutoLaunch from "auto-launch";

import { ipcMain } from "electron";

import { fromApp } from "./ipcGuard";

export const autoLaunch = new AutoLaunch({
  name: "Zrzur",
});

export function initAutoLaunch() {
  // always the state as it is now: the page shows what the system really does
  const current = () => autoLaunch.isEnabled().catch(() => false);

  ipcMain.handle("getAutostart", async (event) => {
    if (!fromApp(event)) return false;
    return current();
  });

  ipcMain.handle("setAutostart", async (event, state: unknown) => {
    if (!fromApp(event)) return false;
    if (typeof state !== "boolean") return current();
    try {
      if (state) await autoLaunch.enable();
      else await autoLaunch.disable();
    } catch (error) {
      // e.g. an app run from a temporary copy (macOS App Translocation)
      // can't be added to the login items: the switch shows it stayed off
      console.error("[autostart] could not change it", error);
    }
    return current();
  });
}
