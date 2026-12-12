/**
 * The game overlay (`src-tauri/src/overlay.rs`): the page says who is in its
 * call, the app shows them in a corner over a game (Windows).
 *
 * `update(call)` takes `{ channel, people: [{ id, name, avatar, speaking,
 * muted, deafened, me, sharing }] }`, or `null` when the call ends. It may
 * be called as often as the page likes: the same call is sent once, and at
 * most every 100 ms (the speaking ring follows the voice within that).
 *
 * Open (its key, Shift+\` by default), the overlay has the call's controls
 * and a chat. What the person does there comes back as actions
 * (`onAction`): `{ type: "toggleMute" | "toggleDeafen" | "leave" }`,
 * `{ type: "volume", id, value }`, `{ type: "openChat" | "openInApp",
 * channel? }`, `{ type: "send", channel, text }`, and `{ type: "open",
 * open }` when it opens or closes. `notify(toast)` shows a new message over
 * the game; `chat(view)` says what the chat shows (null: nothing).
 *
 * The overlay also shows cameras and shared screens (`tiles` in the call)
 * and what the person plays (`playing`). While a widget that shows them is
 * on screen the app asks for stills with `{ type: "frames", camera, screen }`
 * and the page sends them with `frames({ [tileId]: "data:image/jpeg;..." })`.
 * The camera and screen share are toggled with `toggleCamera`/`toggleShare`,
 * and `{ type: "watch", id }` starts receiving someone's screen.
 */
import { expose, invoke } from "./ipc";

export type OverlayPerson = {
  id: string;
  name: string;
  avatar?: string;
  speaking?: boolean;
  muted?: boolean;
  deafened?: boolean;
  me?: boolean;
  sharing?: boolean;
  /** How loud you hear them (1 as they are, up to 3) */
  volume?: number;
};

export type OverlayToast = {
  title: string;
  body?: string;
  avatar?: string;
  channel?: string;
};

export type OverlayChat = {
  channel: string;
  title: string;
  canSend: boolean;
  messages: {
    id: string;
    author: string;
    avatar?: string;
    text: string;
    time?: string;
    me?: boolean;
  }[];
};

export type OverlayAction = { type: string; [key: string]: unknown };

export type OverlayTile = {
  id: string;
  person: string;
  name: string;
  kind: "camera" | "screen";
  watching?: boolean;
  me?: boolean;
};

export type OverlayPlaying = { name: string; since?: number; picture?: string };

export type OverlayCall = {
  channel?: string;
  server?: string;
  connected?: boolean;
  camera?: boolean;
  sharing?: boolean;
  people: OverlayPerson[];
  tiles?: OverlayTile[];
  playing?: OverlayPlaying | null;
};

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
  const playing = call.playing;
  return JSON.stringify({
    channel: String(call.channel ?? ""),
    server: String(call.server ?? ""),
    connected: call.connected !== false,
    camera: call.camera === true,
    sharing: call.sharing === true,
    tiles: (Array.isArray(call.tiles) ? call.tiles : []).slice(0, 12).map((t) => ({
      id: String(t.id ?? ""),
      person: String(t.person ?? ""),
      name: String(t.name ?? ""),
      kind: t.kind === "screen" ? "screen" : "camera",
      watching: t.watching === true,
      me: t.me === true,
    })),
    playing:
      playing && typeof playing.name === "string" && playing.name
        ? {
            name: playing.name,
            since:
              typeof playing.since === "number" && Number.isFinite(playing.since) ? playing.since : 0,
            picture: typeof playing.picture === "string" ? playing.picture : "",
          }
        : null,
    people: call.people.slice(0, 50).map((p) => ({
      id: String(p.id ?? ""),
      name: String(p.name ?? ""),
      avatar: typeof p.avatar === "string" ? p.avatar : "",
      speaking: p.speaking === true,
      muted: p.muted === true,
      deafened: p.deafened === true,
      me: p.me === true,
      sharing: p.sharing === true,
      volume: typeof p.volume === "number" && Number.isFinite(p.volume) ? p.volume : 1,
    })),
  });
}

const actions = new Set<(action: OverlayAction) => void>();

/** The app tells the page what the person did in the overlay */
export function installOverlay(): void {
  expose("__zrzurOverlay", {
    action: (action: unknown) => {
      if (!action || typeof action !== "object") return;
      for (const cb of actions) {
        try {
          cb(action as OverlayAction);
        } catch (error) {
          console.error(error);
        }
      }
    },
  });
}

let lastChat = "";

export const overlay = Object.freeze({
  update(call: OverlayCall | null): void {
    waiting = plain(call);
    if (!timer) send();
  },
  /** `{ available, on, always, speakingOnly, corner, key, keyLabel, notifications, bigAvatars, names, open }` */
  state: (): Promise<unknown> => invoke("overlay", { op: "state" }),
  /** a new message, shown over a game (the app decides whether) */
  notify(toast: OverlayToast): void {
    invoke("overlay", {
      op: "notify",
      args: {
        title: String(toast.title ?? ""),
        body: String(toast.body ?? ""),
        avatar: typeof toast.avatar === "string" ? toast.avatar : "",
        channel: String(toast.channel ?? ""),
      },
    }).catch(() => undefined);
  },
  /** what the overlay's chat shows (null: nothing); the same view is sent once */
  chat(view: OverlayChat | null): void {
    const text = JSON.stringify(view ?? null);
    if (text === lastChat) return;
    lastChat = text;
    invoke("overlay", { op: "chat", args: JSON.parse(text) }).catch(() => undefined);
  },
  /** open the overlay over the game, or give the game back */
  open: (open: boolean): Promise<unknown> => invoke("overlay", { op: "open", args: open === true }),
  /** what the person did in the overlay; returns a function that stops listening */
  onAction(cb: (action: OverlayAction) => void): () => void {
    actions.add(cb);
    return () => actions.delete(cb);
  },
  /** sample people in the chosen corner for ten seconds */
  preview: (): Promise<unknown> => invoke("overlay", { op: "preview" }),
  /** stills of cameras and screens (small JPEGs), only when the app asked */
  frames(frames: Record<string, string>): void {
    const args: Record<string, string> = {};
    for (const [id, data] of Object.entries(frames ?? {})) {
      if (typeof data === "string" && data.startsWith("data:image/jpeg;base64,")) args[id] = data;
    }
    if (Object.keys(args).length === 0) return;
    invoke("overlay", { op: "frames", args }).catch(() => undefined);
  },
});
