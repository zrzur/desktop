/** `window.desktopConfig`: the desktop settings, as in the Electron app */
import { expose, fire, invoke } from "./ipc";
import type { DesktopConfig } from "./types";

let current: DesktopConfig;
/** Changes made before the settings as they are now came back */
let pendingChanges: Partial<DesktopConfig> = {};

export function currentConfig(): DesktopConfig {
  return current;
}

/**
 * The spelling check (Desktop settings). Electron turned it off for the
 * whole session; WebView2 has no such switch, so every field that takes
 * text is told, also those the page adds later.
 */
const FIELDS = "textarea, input:not([type]), input[type=text], input[type=search], [contenteditable]";
const MARK = "data-zrzur-nospell";
let watcher: MutationObserver | undefined;

function markFields(root: ParentNode): void {
  for (const el of root.querySelectorAll<HTMLElement>(FIELDS)) {
    if (el.hasAttribute(MARK)) continue;
    el.setAttribute(MARK, el.getAttribute("spellcheck") ?? "");
    el.spellcheck = false;
  }
}

function applySpellcheck(on: boolean): void {
  if (on) {
    watcher?.disconnect();
    watcher = undefined;
    for (const el of document.querySelectorAll<HTMLElement>(`[${MARK}]`)) {
      const before = el.getAttribute(MARK);
      el.removeAttribute(MARK);
      if (before) el.setAttribute("spellcheck", before);
      else el.removeAttribute("spellcheck");
    }
    return;
  }
  if (watcher) return;
  const start = (): void => {
    markFields(document);
    watcher = new MutationObserver((changes) => {
      for (const change of changes) {
        for (const node of change.addedNodes) {
          if (!(node instanceof HTMLElement)) continue;
          if (node.matches(FIELDS)) markFields(node.parentElement ?? document);
          else markFields(node);
        }
      }
    });
    watcher.observe(document.documentElement, { childList: true, subtree: true });
  };
  if (document.documentElement) start();
  else addEventListener("DOMContentLoaded", start, { once: true });
}

export function installConfig(initial: DesktopConfig): void {
  current = initial;
  applySpellcheck(initial.spellchecker !== false);
  // the start data is the window's first one: after a change and a reload
  // it is old, so the settings as they are now replace it
  void invoke<DesktopConfig>("config_get")
    .then((now) => {
      if (!now || typeof now !== "object") return;
      current = { ...now, ...pendingChanges };
      pendingChanges = {};
      applySpellcheck(current.spellchecker !== false);
    })
    .catch(() => undefined);
  expose("desktopConfig", {
    get: (): DesktopConfig => current,
    set: (change: Partial<DesktopConfig>): void => {
      if (!change || typeof change !== "object") return;
      // the window's place is the app's own
      const { windowState: _ignored, ...rest } = change;
      current = { ...current, ...rest };
      pendingChanges = { ...pendingChanges, ...rest };
      if ("spellchecker" in rest) applySpellcheck(rest.spellchecker !== false);
      fire("config_set", { config: rest });
    },
    getAutostart: (): Promise<boolean> => invoke<boolean>("autostart_get"),
    setAutostart: (on: boolean): Promise<boolean> => invoke<boolean>("autostart_set", { on: on === true }),
  });
}
