/** `window.desktopConfig`: the desktop settings, as in the Electron app */
import { expose, fire, invoke } from "./ipc";
import type { DesktopConfig } from "./types";

let current: DesktopConfig;

export function currentConfig(): DesktopConfig {
  return current;
}

export function installConfig(initial: DesktopConfig): void {
  current = initial;
  expose("desktopConfig", {
    get: (): DesktopConfig => current,
    set: (change: Partial<DesktopConfig>): void => {
      if (!change || typeof change !== "object") return;
      // the window's place is the app's own
      const { windowState: _ignored, ...rest } = change;
      current = { ...current, ...rest };
      fire("config_set", { config: rest });
    },
    getAutostart: (): Promise<boolean> => invoke<boolean>("autostart_get"),
    setAutostart: (on: boolean): Promise<boolean> => invoke<boolean>("autostart_set", { on: on === true }),
  });
}
