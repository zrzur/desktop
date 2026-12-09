/**
 * The game overlay (`src-tauri/src/overlay.rs`): the page says who is in its
 * call, the app shows them in a corner over a game (Windows).
 *
 * `update(call)` takes `{ channel, people: [{ id, name, avatar, speaking,
 * muted, deafened, me, sharing }] }`, or `null` when the call ends. It may
 * be called as often as the page likes: the same call is sent once, and at
 * most every 100 ms (the speaking ring follows the voice within that).
 */
import { invoke } from "./ipc";

export type OverlayPerson = {
  id: string;
  name: string;
  avatar?: string;
  speaking?: boolean;
  muted?: boolean;
  deafened?: boolean;
  me?: boolean;
  sharing?: boolean;
};

export type OverlayCall = { channel?: string; people: OverlayPerson[] };

const GAP_MS = 100;

// unknown at first: the first update always goes out, a "no call" too (the
// app may still hold a call from before this page loaded)
let sent = "";
let waiting: string | undefined;
let timer: ReturnType<typeof setTimeout> | undefined;

function send(): void {
  timer = undefined;
  if (waiting === undefined || waiting === sent) {
    waiting = undefined;
    return;
  }
  const text = waiting;
  waiting = undefined;
  sent = text;
  invoke("overlay", { op: "update", args: JSON.parse(text) }).catch(() => undefined);
  // the next change waits for the gap
  timer = setTimeout(send, GAP_MS);
}

function plain(call: OverlayCall | null): string {
  if (!call || !Array.isArray(call.people)) return "null";
  return JSON.stringify({
    channel: String(call.channel ?? ""),
    people: call.people.slice(0, 50).map((p) => ({
      id: String(p.id ?? ""),
      name: String(p.name ?? ""),
      avatar: typeof p.avatar === "string" ? p.avatar : "",
      speaking: p.speaking === true,
      muted: p.muted === true,
      deafened: p.deafened === true,
      me: p.me === true,
      sharing: p.sharing === true,
    })),
  });
}

export const overlay = Object.freeze({
  update(call: OverlayCall | null): void {
    waiting = plain(call);
    if (!timer) send();
  },
  /** `{ available, on, always, speakingOnly, corner }` */
  state: (): Promise<unknown> => invoke("overlay", { op: "state" }),
  /** sample people in the chosen corner for ten seconds */
  preview: (): Promise<unknown> => invoke("overlay", { op: "preview" }),
});
