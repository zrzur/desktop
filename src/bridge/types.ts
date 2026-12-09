/**
 * Types shared by the bridge's parts, and the few web APIs TypeScript's
 * DOM library does not describe yet (WebView2's host messaging, the track
 * generator of the insertable-streams API).
 */

/** The desktop settings, as the Electron app's `DesktopConfig` */
export interface DesktopConfig {
  firstLaunch: boolean;
  customFrame: boolean;
  minimiseToTray: boolean;
  startMinimisedToTray: boolean;
  spellchecker: boolean;
  hardwareAcceleration: boolean;
  discordRpc: boolean;
  /** The game overlay (Windows): on, over every app too, only speakers */
  overlay: boolean;
  overlayAlways: boolean;
  overlaySpeakingOnly: boolean;
  /** 0 top left, 1 top right, 2 bottom left, 3 bottom right */
  overlayCorner: number;
  language: string;
  windowState: {
    x: number;
    y: number;
    width: number;
    height: number;
    isMaximised: boolean;
  };
}

export interface Versions {
  webview: string;
  shell: string;
  desktop: string;
  /** As Node names the system: "win32", "darwin", "linux" */
  platform: string;
  wayland: boolean;
}

/** What the app passes to the bridge when the page starts (bridge.rs) */
export interface Boot {
  origin: string;
  config: DesktopConfig;
  versions: Versions;
  selftest: boolean;
}

export interface KeysStatus {
  state: "on" | "ready" | "permission" | "error" | "unsupported";
  platform: string;
  wayland: boolean;
  detail?: string | null;
}

/** One entry of the page's screen picker (as Electron's preload gave it) */
export interface PickerSource {
  idx: number;
  kind?: "screen" | "window";
  name: string;
  isFullScreen: boolean;
  screenNumber?: number;
  screenCount?: number;
  thumbnail?: string;
  image?: string;
}

// --- web APIs missing from TypeScript's DOM library ---

export interface WebViewSharedBufferEvent extends Event {
  additionalData: unknown;
  getBuffer(): ArrayBuffer;
}

export interface WebViewMessageEvent extends Event {
  data: unknown;
}

/** WebView2's host messaging (`window.chrome.webview`) */
export interface HostWebView {
  addEventListener(type: "sharedbufferreceived", listener: (e: WebViewSharedBufferEvent) => void): void;
  addEventListener(type: "message", listener: (e: WebViewMessageEvent) => void): void;
  releaseBuffer(buffer: ArrayBuffer): void;
}

export interface TrackGenerator extends MediaStreamTrack {
  readonly writable: WritableStream<VideoFrame | AudioData>;
}

export interface TrackGeneratorConstructor {
  new (init: { kind: "video" | "audio" }): TrackGenerator;
}

declare global {
  interface Window {
    __TAURI_INTERNALS__?: {
      invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T>;
    };
    chrome?: { webview?: HostWebView };
    MediaStreamTrackGenerator?: TrackGeneratorConstructor;
  }
}
