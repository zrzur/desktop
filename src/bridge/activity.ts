/**
 * What the person is doing right now (rich presence): programs running,
 * apps over the local RPC and the paired browser extension. The work is in
 * the app (`src-tauri/src/activity`); it runs only while the page says the
 * person shares their activity. Same shape as the Electron app's
 * `native.activity`.
 *
 * The app tells the page through `window.__zrzurActivity`: `update` (what
 * to send to the server), `state` (the settings page) and `ask` (a new app
 * wants to show what you do; its notice was clicked).
 */
import { expose, invoke } from "./ipc";

type Listener = (value: unknown) => void;

const listeners = {
  update: new Set<Listener>(),
  state: new Set<Listener>(),
  ask: new Set<Listener>(),
};

function emit(kind: keyof typeof listeners, value: unknown): void {
  for (const listener of listeners[kind]) {
    try {
      listener(value);
    } catch (error) {
      console.error(error);
    }
  }
}

function listen(kind: keyof typeof listeners, callback: Listener): () => void {
  const listener: Listener = (value) => callback(value);
  listeners[kind].add(listener);
  return () => {
    listeners[kind].delete(listener);
  };
}

const call = (op: string, args?: Record<string, unknown>): Promise<unknown> =>
  invoke("activity", { op, args: args ?? null });

export function installActivity(): void {
  expose("__zrzurActivity", {
    update: (value: unknown) => emit("update", value),
    state: (value: unknown) => emit("state", value),
    ask: (id: unknown) => emit("ask", String(id)),
  });
}

export const activity = Object.freeze({
  state: () => call("state"),
  /** The system's icons of programs on this computer, as data URLs */
  icons: () => call("icons"),
  current: () => call("current"),
  /**
   * The join secret your own game set (`secrets.join`), to pass on when you
   * accept a join request or send an invite; null when there is none
   */
  joinSecret: (applicationId: string) => call("joinSecret", { applicationId: String(applicationId) }),
  /**
   * Join someone's game: hands the secret to the game if it runs and
   * listens, else starts it when it is a Steam game on Zrzur's list.
   * Answers "sent", "launched" or "unavailable".
   */
  join: (target: { applicationId?: string; gameId?: string; name?: string; secret?: string }) =>
    call("join", {
      applicationId: typeof target?.applicationId === "string" ? target.applicationId : undefined,
      gameId: typeof target?.gameId === "string" ? target.gameId : undefined,
      name: typeof target?.name === "string" ? target.name : undefined,
      secret: typeof target?.secret === "string" ? target.secret : undefined,
    }),
  setSharing: (on: boolean) => call("setSharing", { on: on === true }),
  setDetection: (on: boolean) => call("setDetection", { on: on === true }),
  setEntry: (id: string, change: { name?: string; off?: boolean }) =>
    call("setEntry", {
      id: String(id),
      change: {
        name: typeof change?.name === "string" ? change.name : undefined,
        off: typeof change?.off === "boolean" ? change.off : undefined,
      },
    }),
  running: () => call("running"),
  add: (pid: number, name: string, kind: string) =>
    call("add", { pid: Number(pid), name: String(name), kind: String(kind) }),
  removeAdded: (id: string) => call("removeAdded", { id: String(id) }),
  blockApp: (id: string, blocked: boolean) => call("blockApp", { id: String(id), blocked: blocked === true }),
  /** A new app asked to show what you do: Show (true) or Block (false) */
  decideApp: (id: string, show: boolean) => call("decideApp", { id: String(id), show: show === true }),
  onAsk: (callback: (id: string) => void) => listen("ask", (id) => callback(String(id))),
  forgetApp: (id: string) => call("forgetApp", { id: String(id) }),
  setCompat: (on: boolean) => call("setCompat", { on: on === true }),
  startPairing: () => call("startPairing"),
  stopPairing: () => call("stopPairing"),
  onUpdate: (callback: (update: unknown) => void) => listen("update", callback),
  onState: (callback: (state: unknown) => void) => listen("state", callback),
});
