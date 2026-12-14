/**
 * Calls to the app (Rust commands in `src-tauri/src/commands.rs`). The app
 * lets only the Zrzur page and only these commands through
 * (capabilities made at start-up, `src-tauri/src/main.rs`).
 */

export type Command =
  | "config_get"
  | "config_set"
  | "autostart_get"
  | "autostart_set"
  | "window_minimise"
  | "window_maximise"
  | "window_zoom"
  | "window_drag"
  | "window_close"
  | "window_focus"
  | "window_open"
  | "browser_show"
  | "browser_hide"
  | "browser_close"
  | "browser_go"
  | "call_attention"
  | "set_badge_count"
  | "relaunch"
  | "notify"
  | "notify_close"
  | "screen_sources"
  | "screen_start"
  | "screen_rate"
  | "screen_stop"
  | "sound_start"
  | "sound_stop"
  | "keys_status"
  | "keys_set"
  | "keys_feed"
  | "keys_clear"
  | "keys_ask_permission"
  | "activity"
  | "overlay"
  | "update_check"
  | "update_install"
  | "selftest_report";

export function invoke<T = unknown>(cmd: Command, args?: Record<string, unknown>): Promise<T> {
  const ipc = window.__TAURI_INTERNALS__;
  if (!ipc) return Promise.reject(new Error("no app"));
  return ipc.invoke<T>(cmd, args);
}

/** A call whose answer nobody waits for */
export function fire(cmd: Command, args?: Record<string, unknown>): void {
  invoke(cmd, args).catch(() => undefined);
}

/** Defines a frozen, non-writable property on `window` */
export function expose(name: string, value: object): void {
  Object.defineProperty(window, name, { value: Object.freeze(value), configurable: false, writable: false });
}
