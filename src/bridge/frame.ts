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
  // F5 and Ctrl+R reload, as in the Electron app (macOS has them in the
  // View menu). Windows: the browser keys are off in WebView2 (no find,
  // print, history), so reload and zoom are handled here.
  if (versions.platform === "linux" || versions.platform === "win32") {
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
  if (versions.platform === "win32") installZoom();
}

/** Ctrl and + / - / 0, Ctrl and the wheel: the page's zoom (commands.rs) */
function installZoom(): void {
  addEventListener(
    "keydown",
    (e) => {
      if (!e.ctrlKey || e.altKey || e.metaKey) return;
      // by the key's place too: "+" sits on "=" on US keyboards and on its
      // own key on German ones; the number pad has both
      const step =
        e.key === "+" || e.key === "=" || e.code === "NumpadAdd"
          ? 1
          : e.key === "-" || e.code === "NumpadSubtract"
            ? -1
            : e.key === "0" || e.code === "Numpad0"
              ? 0
              : undefined;
      if (step === undefined) return;
      e.preventDefault();
      fire("window_zoom", { step });
    },
    true,
  );
  addEventListener(
    "wheel",
    (e) => {
      if (!e.ctrlKey || e.deltaY === 0) return;
      e.preventDefault();
      fire("window_zoom", { step: e.deltaY < 0 ? 1 : -1 });
    },
    { capture: true, passive: false },
  );
}
