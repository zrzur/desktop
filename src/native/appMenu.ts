import { Menu, type MenuItemConstructorOptions, app, shell } from "electron";

const HELP_URL = "https://zrzur.com/guide";
const LEGAL_URL = "https://zrzur.com/legal";

/**
 * The menu bar of macOS: the app's own menus, as other desktop chat apps
 * have them. Edit carries the system's copy, paste and undo (a Mac app has
 * no keyboard shortcuts for them without it); View has no developer tools
 * in an installed app. Windows and Linux have no menu bar: the app draws
 * its own title bar there.
 */
export function macMenuTemplate(packaged: boolean): MenuItemConstructorOptions[] {
  const name = app.getName() === "Electron" ? "Zrzur" : app.getName();
  return [
    {
      label: name,
      submenu: [
        { role: "about", label: `About ${name}` },
        { type: "separator" },
        { role: "services" },
        { type: "separator" },
        { role: "hide", label: `Hide ${name}` },
        { role: "hideOthers" },
        { role: "unhide" },
        { type: "separator" },
        { role: "quit", label: `Quit ${name}` },
      ],
    },
    {
      role: "editMenu",
    },
    {
      label: "View",
      submenu: [
        { role: "reload" },
        ...(packaged ? [] : ([{ role: "toggleDevTools" }] as MenuItemConstructorOptions[])),
        { type: "separator" },
        { role: "resetZoom" },
        { role: "zoomIn" },
        { role: "zoomOut" },
        { type: "separator" },
        { role: "togglefullscreen" },
      ],
    },
    {
      role: "window",
      submenu: [
        { role: "minimize" },
        { role: "zoom" },
        { type: "separator" },
        { role: "front" },
        { type: "separator" },
        { role: "close" },
      ],
    },
    {
      role: "help",
      submenu: [
        { label: `${name} Help`, click: () => void shell.openExternal(HELP_URL) },
        { label: "Terms and Privacy", click: () => void shell.openExternal(LEGAL_URL) },
      ],
    },
  ];
}

/** Sets the menu bar on macOS; none elsewhere (the window has its own) */
export function installAppMenu() {
  if (process.platform !== "darwin") {
    Menu.setApplicationMenu(null);
    return;
  }
  Menu.setApplicationMenu(Menu.buildFromTemplate(macMenuTemplate(app.isPackaged)));
}
