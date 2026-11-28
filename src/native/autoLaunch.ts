import AutoLaunch from "auto-launch";

import { ipcMain } from "electron";

import { fromApp } from "./ipcGuard";

export const autoLaunch = new AutoLaunch({
  name: "Zrzur",
});

export function initAutoLaunch() {
  ipcMain.handle("getAutostart", async (event) => {
    if (!fromApp(event)) return false;
    const enabled = await autoLaunch.isEnabled();
    return enabled;
  });

  ipcMain.handle("setAutostart", async (event, state: unknown) => {
    if (!fromApp(event) || typeof state !== "boolean") return;
    if (state) {
      await autoLaunch.enable();
      console.log("Received new configuration autoStart: true");
    } else {
      await autoLaunch.disable();
      console.log("Received new configuration autoStart: false");
    }

    const enabled = await autoLaunch.isEnabled();
    return enabled;
  });
}
