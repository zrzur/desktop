import type { IpcMainEvent, IpcMainInvokeEvent } from "electron";

import { mainWindow } from "./window";

/**
 * Whether an IPC message comes from the app's own window and its top frame:
 * not from another window (a sign-in window) or a frame inside the page.
 */
export function fromApp(event: IpcMainEvent | IpcMainInvokeEvent): boolean {
  const win = mainWindow;
  if (!win || win.isDestroyed()) return false;
  if (event.sender !== win.webContents) return false;
  const frame = (event as { senderFrame?: unknown }).senderFrame;
  return !frame || frame === win.webContents.mainFrame;
}
