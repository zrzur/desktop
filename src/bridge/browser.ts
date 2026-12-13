/**
 * The browser inside the app (proposal 0041): the page's browser tab asks
 * the app to lay a view of a web page over its own area, and hears back
 * where the view went (address, title, loading, links of other sites,
 * sound).
 *
 * The view itself has no bridge and no command (browser.rs); only this
 * page, the app's own, drives it.
 */
import { expose, fire, invoke } from "./ipc";

export type BrowserRect = { x: number; y: number; width: number; height: number };

export type BrowserState = {
  id: number;
  url?: string;
  title?: string;
  loading?: boolean;
  /** a link of another site: the page offers it, the view stays */
  outside?: string;
  /** the site plays sound; muted by the person */
  audio?: boolean;
  muted?: boolean;
};

type Listener = (state: BrowserState) => void;
const listeners = new Set<Listener>();

const place = (rect: BrowserRect) => ({
  x: Number(rect.x) || 0,
  y: Number(rect.y) || 0,
  width: Number(rect.width) || 0,
  height: Number(rect.height) || 0,
  // the page's pixels to the screen's: the screen's scale and the page zoom
  ratio: window.devicePixelRatio || 1,
});

export const browser = {
  /** Lay the view `id` over `rect` (made at `url` the first time) */
  show: (id: number, url: string, rect: BrowserRect) =>
    invoke("browser_show", { id: Number(id), url: String(url), rect: place(rect) }),
  hide: (id: number) => fire("browser_hide", { id: Number(id) }),
  close: (id: number) => fire("browser_close", { id: Number(id) }),
  /** back, forward, reload, stop, mute, unmute, or open `url` */
  go: (id: number, action: string, url?: string) =>
    invoke("browser_go", {
      id: Number(id),
      action: String(action),
      url: url === undefined ? null : String(url),
    }),
  onState: (callback: Listener) => {
    listeners.add(callback);
    return () => {
      listeners.delete(callback);
    };
  },
};

export function installBrowser(): void {
  // the app tells the page about its views through here
  expose("__zrzurBrowser", {
    state: (state: BrowserState) => {
      for (const listener of listeners) {
        try {
          listener(state);
        } catch (error) {
          console.error(error);
        }
      }
    },
  });
}
