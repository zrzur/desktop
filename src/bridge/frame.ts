/**
 * The window's frame and keys the Electron app handled itself: the page's
 * own title bar moves the window (Electron read `-webkit-app-region`
 * itself), and reload keys on systems whose web view has none.
 */
import { fire } from "./ipc";
import type { DesktopConfig, Versions } from "./types";

/** A press here drags the window: buttons and links in the bar stay theirs */
function dragFrom(target: EventTarget | null): boolean {
  for (let el = target instanceof Element ? target : null; el && el !== document.body; el = el.parentElement) {
    const style = el instanceof HTMLElement ? el.style : undefined;
    const region = style?.getPropertyValue("-webkit-app-region") || style?.getPropertyValue("app-region");
    if (region === "no-drag" || el.matches("a, button, input, textarea, select, [role=button], [contenteditable]")) {
      return false;
    }
    if (region === "drag" || el.hasAttribute("data-desktop-titlebar")) return true;
  }
  return false;
}

export function installFrame(versions: Versions, config: DesktopConfig): void {
  if (versions.platform === "darwin" || config.customFrame !== false) {
    addEventListener(
      "mousedown",
      (e) => {
        if (e.button !== 0 || !dragFrom(e.target)) return;
        e.preventDefault();
        if (e.detail === 2) fire("window_maximise");
        else if (e.detail === 1) fire("window_drag");
      },
      true,
    );
  }
  // F5 and Ctrl+R reload, as in the Electron app (WebView2 has them
  // already; macOS has them in the View menu)
  if (versions.platform === "linux") {
    addEventListener(
      "keydown",
      (e) => {
        const reload = e.key === "F5" || (e.ctrlKey && !e.shiftKey && !e.altKey && e.key.toLowerCase() === "r");
        if (!reload) return;
        e.preventDefault();
        location.reload();
      },
      true,
    );
  }
}
