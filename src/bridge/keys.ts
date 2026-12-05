/**
 * Keys that work in games (`window.native.globalKeys`): push to talk, push
 * to mute, mute and deafen from any app. The listener (keys.rs) runs only
 * while the page holds binds, and the page hears only its own binds.
 */
import { expose, fire, invoke } from "./ipc";
import type { KeysStatus, Versions } from "./types";

type EventCallback = (action: string, down: boolean, focused?: boolean) => void;
type StatusCallback = (status: KeysStatus) => void;

const events = new Set<EventCallback>();
const statuses = new Set<StatusCallback>();
let on = false;

const note = (status: KeysStatus): KeysStatus => {
  on = !!status && status.state === "on";
  return status;
};

export const globalKeys = Object.freeze({
  status: (): Promise<KeysStatus> => invoke<KeysStatus>("keys_status").then(note),
  set: (binds: unknown): Promise<KeysStatus> => invoke<KeysStatus>("keys_set", { binds: binds ?? {} }).then(note),
  clear: (): void => {
    on = false;
    fire("keys_clear");
  },
  askPermission: (): Promise<KeysStatus> => invoke<KeysStatus>("keys_ask_permission"),
  onEvent: (callback: EventCallback): (() => void) => {
    events.add(callback);
    return () => events.delete(callback);
  },
  onStatus: (callback: StatusCallback): (() => void) => {
    statuses.add(callback);
    return () => statuses.delete(callback);
  },
});

export function installKeys(versions: Versions): void {
  // the app tells the page about its binds through here
  expose("__zrzurKeys", {
    event: (action: unknown, down: unknown, focused: unknown) => {
      for (const cb of events) {
        try {
          cb(String(action), down === true, focused === true);
        } catch (error) {
          console.error(error);
        }
      }
    },
    status: (status: KeysStatus) => {
      note(status);
      for (const cb of statuses) {
        try {
          cb(status);
        } catch (error) {
          console.error(error);
        }
      }
    },
  });

  // Windows does not hand the app's own hook the keys typed into the app's
  // own window: while it is in front, the page passes them on instead (the
  // app's matcher ignores a key it already has down)
  if (versions.platform !== "win32") return;
  const feed = (code: string, down: boolean) => {
    if (on) fire("keys_feed", { code, down });
  };
  const onKey = (e: KeyboardEvent) => {
    if (!e.repeat) feed(e.code, e.type === "keydown");
  };
  const BUTTONS: Record<number, string> = { 1: "Mouse3", 3: "Mouse4", 4: "Mouse5" };
  const onButton = (e: MouseEvent) => {
    const code = BUTTONS[e.button];
    if (code) feed(code, e.type === "mousedown");
  };
  addEventListener("keydown", onKey, true);
  addEventListener("keyup", onKey, true);
  addEventListener("mousedown", onButton, true);
  addEventListener("mouseup", onButton, true);
}
