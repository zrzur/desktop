/**
 * Notifications as the system's own: Windows (WebView2 shows none) and
 * macOS (its web view has none). Same shape as the web's `Notification`;
 * a click on the system's notification comes back here and runs the page's
 * own handler (it opens the conversation).
 */
import { expose, fire, invoke } from "./ipc";
import type { Versions } from "./types";

const notices = new Map<number, SystemNotification>();
/**
 * Ids go on from where the last page stopped (the app keeps the system's
 * notifications, by id, across reloads): each page starts at its own
 * time in tenths of a second, so a click on an older notification never
 * opens another one's chat. Fits the app's u32 for years.
 */
let lastNotice = Math.floor(Date.now() / 100) % 0xc000_0000;
let platform = "";

/**
 * The person's picture as a small PNG for the toast (Windows); none when
 * it cannot be read (another site that does not allow it)
 */
async function pictureOf(src: unknown): Promise<string | undefined> {
  if (!src || platform !== "win32") return undefined;
  try {
    const res = await fetch(new URL(String(src), location.href), { credentials: "omit" });
    if (!res.ok) return undefined;
    const bitmap = await createImageBitmap(await res.blob());
    const size = 96;
    const canvas = new OffscreenCanvas(size, size);
    const scale = Math.max(size / bitmap.width, size / bitmap.height);
    const w = bitmap.width * scale;
    const h = bitmap.height * scale;
    canvas.getContext("2d")?.drawImage(bitmap, (size - w) / 2, (size - h) / 2, w, h);
    bitmap.close();
    const bytes = new Uint8Array(await (await canvas.convertToBlob({ type: "image/png" })).arrayBuffer());
    let bin = "";
    for (let i = 0; i < bytes.length; i += 0x8000) {
      bin += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
    }
    return btoa(bin);
  } catch {
    return undefined;
  }
}

type Handler = ((this: SystemNotification, e: Event) => unknown) | null;

class SystemNotification extends EventTarget {
  readonly #id: number;
  readonly title: string;
  readonly body: string;
  readonly tag: string;
  readonly icon: string;
  readonly data: unknown;
  readonly silent: boolean;
  readonly requireInteraction: boolean;
  onclick: Handler = null;
  onshow: Handler = null;
  onclose: Handler = null;
  onerror: Handler = null;

  static get permission(): NotificationPermission {
    return "granted";
  }

  static requestPermission(callback?: (p: NotificationPermission) => void): Promise<NotificationPermission> {
    callback?.("granted");
    return Promise.resolve("granted");
  }

  constructor(title: string, options: NotificationOptions = {}) {
    super();
    this.title = String(title ?? "");
    this.body = String(options.body ?? "");
    this.tag = String(options.tag ?? "");
    this.icon = String(options.icon ?? "");
    this.data = options.data;
    this.silent = options.silent === true;
    this.requireInteraction = options.requireInteraction === true;
    const id = (this.#id = ++lastNotice);
    notices.set(id, this);
    // only the last 50 can still be clicked
    if (notices.size > 50) {
      const oldest = notices.keys().next().value;
      if (oldest !== undefined) notices.delete(oldest);
    }
    // over a game too: the overlay shows it there (Windows keeps its own
    // notifications quiet while a game is in front); the app decides
    // whether a game is in front
    if (platform === "win32") {
      const icon = String(options.icon ?? "");
      invoke("overlay", {
        op: "notice",
        args: { title: this.title, body: this.body, icon: icon.startsWith("https://") ? icon : "" },
      }).catch(() => undefined);
    }
    void pictureOf(options.icon).then((icon) =>
      fire("notify", {
        id,
        title: this.title,
        body: this.body,
        icon: icon ?? null,
        silent: this.silent,
        sticky: this.requireInteraction,
        tag: this.tag || null,
      }),
    );
    queueMicrotask(() => this.#emit("show", this.onshow));
  }

  close(): void {
    fire("notify_close", { id: this.#id });
    this.#emit("close", this.onclose);
  }

  #emit(type: string, handler: Handler, cancelable = false): void {
    const e = new Event(type, { cancelable });
    try {
      handler?.call(this, e);
    } catch (error) {
      console.error(error);
    }
    this.dispatchEvent(e);
  }

  /** The system's notification was clicked */
  clicked(): void {
    this.#emit("click", this.onclick, true);
  }
}

export function installNotifications(versions: Versions): void {
  platform = versions.platform;
  if (platform !== "win32" && typeof window.Notification !== "undefined") return;
  Object.defineProperty(window, "Notification", { value: SystemNotification, configurable: true });
  expose("__zrzurNotify", {
    click: (id: number) => notices.get(id)?.clicked(),
  });
}
