/**
 * What the Zrzur page sees of the desktop app: the same names as the
 * Electron app's preload (`window.native`, `window.desktopConfig`), so the
 * web app needs no change.
 *
 * Built by `pnpm run bridge` into `src-tauri/gen/bridge.js` (one script, no
 * imports), which the app runs before the page's own scripts. The app wraps
 * it in a function whose parameter `__zrzurBoot` carries this page's start
 * data (bridge.rs). Nothing is added to the page unless it is the Zrzur page
 * itself.
 */
import { activity, installActivity } from "./activity";
import { browser, installBrowser } from "./browser";
import { installConfig } from "./config";
import { installFrame } from "./frame";
import { expose, fire } from "./ipc";
import { globalKeys, installKeys } from "./keys";
import { installNotifications } from "./notifications";
import { installOverlay, overlay } from "./overlay";
import { canShare, installScreenShare, pickerBridge } from "./screen";
import { installSelftest } from "./selftest";
import type { Boot } from "./types";

declare const __zrzurBoot: Boot;

/**
 * WebView2 (Edge) adds its own eye to password fields, beside the web app's
 * own: two eyes (owner, 2026-12-05). Chrome and the Electron app show none.
 */
function hideEdgeExtras(): void {
  // a sheet of the document itself, not an element: a <style> added from
  // here did not stay in the page
  const sheet = new CSSStyleSheet();
  sheet.replaceSync("input::-ms-reveal,input::-ms-clear{display:none!important}");
  document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
}

function start(boot: Boot): void {
  if (location.origin !== boot.origin) return;
  const { versions, config } = boot;
  if (versions.platform === "win32") hideEdgeExtras();

  installNotifications(versions);
  installConfig(config);
  const screenShare = canShare(versions);
  if (screenShare) installScreenShare();
  installKeys(versions);
  installOverlay();
  installFrame(versions, config);
  installActivity();
  installBrowser();

  expose("native", {
    versions: Object.freeze({
      node: () => "",
      chrome: () => versions.webview,
      electron: () => versions.shell,
      desktop: () => versions.desktop,
    }),
    // the system, so the app shows the macOS, Windows or Linux shortcuts
    platform: versions.platform,
    minimise: () => fire("window_minimise"),
    maximise: () => fire("window_maximise"),
    close: () => fire("window_close"),
    setBadgeCount: (count: number) => fire("set_badge_count", { count: Number(count) || 0 }),
    /** A notification was clicked: the window comes back and in front */
    focusWindow: () => fire("window_focus"),
    /** A place of the app in a window of its own (proposal 0040) */
    openWindow: (path: string) => fire("window_open", { path: String(path) }),
    /** The browser inside the app (proposal 0041) */
    browser,
    /** A call rings (true) or stopped ringing (false): the taskbar flashes */
    callAttention: (on: boolean) => fire("call_attention", { on: on === true }),
    /** Restart the app (after a setting that needs it) */
    relaunch: () => fire("relaunch"),
    retryLoad: () => location.reload(),
    isWayland: () => Promise.resolve(versions.wayland === true),
    // the page's own screen picker (Windows; see screen.ts)
    ...(screenShare ? pickerBridge : {}),
    globalKeys,
    activity,
    overlay,
  });

  if (boot.selftest) installSelftest();
}

start(__zrzurBoot);
