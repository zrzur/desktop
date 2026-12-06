/**
 * Screen sharing on Windows, as in the Electron app: the app lists the
 * screens and windows, the page's own picker asks which, and the app
 * captures it itself (screen.rs). No web view picker, no "… is sharing your
 * screen" bar. Frames come through memory shared with the app and become a
 * video track; WebRTC sends them at the display size each frame carries
 * (the size the chosen quality asks for). With "share sound", the
 * computer's sound without the app's own (loopback.rs) becomes an audio
 * track the same way.
 */
import { expose, fire, invoke } from "./ipc";
import { fit, limit } from "./media";
import type {
  HostWebView,
  PickerSource,
  TrackGenerator,
  TrackGeneratorConstructor,
  Versions,
  WebViewSharedBufferEvent,
} from "./types";

/** A source as screen.rs lists it */
interface NativeSource {
  id: string;
  kind: "screen" | "window";
  name: string;
  thumbnail?: string;
  image?: string;
}

interface Started {
  session: number;
  width: number;
  height: number;
  surface: "monitor" | "window";
}

interface ScreenLayout {
  zrzurScreen: number;
  slots: number;
  slotBytes: number;
  header: number;
}

interface SoundLayout {
  zrzurSound: number;
  slots: number;
  slotBytes: number;
  header: number;
  sampleRate: number;
  channels: number;
}

interface FrameMessage {
  zrzurFrame: number;
  slot: number;
  seq: number;
  width: number;
  height: number;
}

interface SoundMessage {
  zrzurSoundFrame: number;
  slot: number;
  seq: number;
  frames: number;
}

interface Sound {
  session: number;
  buffer: ArrayBuffer | null;
  layout: SoundLayout | null;
  chunk(m: SoundMessage): void;
  end(): void;
}

interface Share {
  session: number;
  buffer: ArrayBuffer | null;
  layout: ScreenLayout | null;
  sound: Sound | null;
  frame(m: FrameMessage): void;
  end(fromApp: boolean): void;
}

type PickerCallback = (sources: PickerSource[]) => void;

const isNumber = (v: unknown): v is number => typeof v === "number" && Number.isFinite(v);
const isObject = (v: unknown): v is Record<string, unknown> => !!v && typeof v === "object";

let pickerCallback: PickerCallback | null = null;
let pickerAnswer: ((idx: number, audio: boolean) => void) | null = null;
let sharing: Share | null = null;

/** Whether this web view can share the app's own way (Windows, WebView2) */
export function canShare(versions: Versions): boolean {
  return (
    versions.platform === "win32" &&
    typeof window.MediaStreamTrackGenerator === "function" &&
    typeof VideoFrame === "function" &&
    !!window.chrome?.webview &&
    !!navigator.mediaDevices?.getDisplayMedia
  );
}

/** What `window.native` gets for the page's own picker */
export const pickerBridge = {
  onceScreenPicker: (callback: PickerCallback): void => {
    pickerCallback = typeof callback === "function" ? callback : null;
  },
  screenPickerCallback: (idx: number, audio: boolean): void => {
    pickerAnswer?.(Number(idx), audio === true);
  },
};

export function installScreenShare(): void {
  const webview = window.chrome?.webview as HostWebView;
  const Generator = window.MediaStreamTrackGenerator as TrackGeneratorConstructor;
  const release = (buffer: ArrayBuffer) => {
    try {
      webview.releaseBuffer(buffer);
    } catch {
      // already released
    }
  };
  const soundWaiting = new Map<number, { buffer: ArrayBuffer; info: SoundLayout }>();

  // a share left running by a page that went away
  fire("screen_stop", { session: 0 });
  fire("sound_stop", { session: 0 });

  webview.addEventListener("sharedbufferreceived", (e: WebViewSharedBufferEvent) => {
    const info = e.additionalData;
    const buffer = e.getBuffer();
    if (isObject(info) && isNumber(info.zrzurSound)) {
      const layout = info as unknown as SoundLayout;
      // it may come before sound_start has answered: kept for its session
      const sound = sharing?.sound;
      if (sound && layout.zrzurSound === sound.session) {
        if (sound.buffer) release(sound.buffer);
        sound.buffer = buffer;
        sound.layout = layout;
      } else {
        const old = soundWaiting.get(layout.zrzurSound);
        if (old) release(old.buffer);
        soundWaiting.set(layout.zrzurSound, { buffer, info: layout });
        // nobody claimed it in time: let it go
        setTimeout(() => {
          const w = soundWaiting.get(layout.zrzurSound);
          if (w && w.buffer === buffer) {
            soundWaiting.delete(layout.zrzurSound);
            release(buffer);
          }
        }, 5000);
      }
      return;
    }
    if (!sharing || !isObject(info) || info.zrzurScreen !== sharing.session) {
      release(buffer);
      return;
    }
    if (sharing.buffer) release(sharing.buffer);
    sharing.buffer = buffer;
    sharing.layout = info as unknown as ScreenLayout;
  });

  webview.addEventListener("message", (e) => {
    const m = e.data;
    if (!sharing || !isObject(m)) return;
    if (m.zrzurFrame === sharing.session) sharing.frame(m as unknown as FrameMessage);
    else if (sharing.sound && m.zrzurSoundFrame === sharing.sound.session) {
      sharing.sound.chunk(m as unknown as SoundMessage);
    }
  });

  expose("__zrzurScreen", {
    ended: (session: number) => {
      if (sharing && sharing.session === session) sharing.end(true);
    },
  });

  /** An audio track fed from the app's recording: 20 ms pieces */
  const startSound = async (share: Share): Promise<MediaStreamTrack | null> => {
    if (typeof AudioData !== "function") return null;
    const session = await invoke<number>("sound_start");
    const track: TrackGenerator = new Generator({ kind: "audio" });
    const writer = track.writable.getWriter();
    const stopTrack = MediaStreamTrack.prototype.stop.bind(track);
    let next = 0;
    const sound: Sound = {
      session,
      buffer: null,
      layout: null,
      chunk: (m) => {
        const L = sound.layout;
        if (!sound.buffer || !L) return;
        let data: Float32Array<ArrayBuffer>;
        try {
          const marks = new Uint32Array(sound.buffer, 0, L.slots);
          if (marks[m.slot] !== m.seq) return;
          const start = L.header + m.slot * L.slotBytes;
          data = new Float32Array(sound.buffer.slice(start, start + m.frames * L.channels * 4));
          // written over while it was read: dropped
          if (marks[m.slot] !== m.seq) return;
        } catch {
          return;
        }
        const now = Math.round(performance.now() * 1000);
        // pieces back to back unless the clock ran away
        if (next < now - 100_000 || next > now + 200_000) next = now;
        const piece = new AudioData({
          format: "f32",
          sampleRate: L.sampleRate,
          numberOfFrames: m.frames,
          numberOfChannels: L.channels,
          timestamp: next,
          data,
        });
        next += Math.round((m.frames / L.sampleRate) * 1e6);
        writer.write(piece).catch(() => piece.close());
      },
      end: () => {
        if (share.sound !== sound) return;
        share.sound = null;
        if (sound.buffer) release(sound.buffer);
        sound.buffer = null;
        fire("sound_stop", { session });
        writer.close().catch(() => undefined);
        stopTrack();
      },
    };
    share.sound = sound;
    const early = soundWaiting.get(session);
    if (early) {
      soundWaiting.delete(session);
      sound.buffer = early.buffer;
      sound.layout = early.info;
    }
    Object.defineProperties(track, {
      stop: { value: () => sound.end(), configurable: true },
      getSettings: {
        value: () => ({
          deviceId: "zrzur-sound",
          sampleRate: 48000,
          channelCount: 2,
          echoCancellation: false,
          autoGainControl: false,
          noiseSuppression: false,
        }),
        configurable: true,
      },
      applyConstraints: { value: async () => undefined, configurable: true },
    });
    return track;
  };

  const original = navigator.mediaDevices.getDisplayMedia.bind(navigator.mediaDevices);
  navigator.mediaDevices.getDisplayMedia = async function (opts: DisplayMediaStreamOptions = {}): Promise<MediaStream> {
    // a page without its own picker gets the web view's
    if (!pickerCallback) return original(opts);
    const list = await invoke<NativeSource[]>("screen_sources");
    if (!list.length) return original(opts);
    const screens = list.filter((s) => s.kind === "screen").length;
    let n = 0;
    const sources: PickerSource[] = list.map((s, idx) => ({
      idx,
      kind: s.kind,
      name: s.name,
      isFullScreen: s.kind === "screen",
      ...(s.kind === "screen" ? { screenNumber: ++n, screenCount: screens } : {}),
      thumbnail: s.thumbnail || undefined,
      image: s.image || undefined,
    }));
    const picked = await new Promise<{ idx: number; audio: boolean }>((resolve) => {
      pickerAnswer?.(-1, false);
      pickerAnswer = (idx, audio) => resolve({ idx, audio });
      const show = pickerCallback;
      pickerCallback = null;
      try {
        show?.(sources);
      } catch {
        resolve({ idx: -1, audio: false });
      }
    });
    pickerAnswer = null;
    const chosen = Number.isInteger(picked.idx) ? list[picked.idx] : undefined;
    if (!chosen) throw new DOMException("Permission denied", "NotAllowedError");

    const video: MediaTrackConstraints = isObject(opts.video) ? opts.video : {};
    let box = { w: limit(video.width), h: limit(video.height), fps: limit(video.frameRate) || 30 };
    sharing?.end(false);
    let started: Started;
    try {
      started = await invoke<Started>("screen_start", { id: chosen.id, fps: Math.round(box.fps) });
    } catch (e) {
      throw new DOMException(`Could not start video source: ${String(e)}`, "NotReadableError");
    }

    const gen: TrackGenerator = new Generator({ kind: "video" });
    const writer = gen.writable.getWriter();
    const stopTrack = MediaStreamTrack.prototype.stop.bind(gen);
    let size = { w: started.width, h: started.height };
    let constraints: MediaTrackConstraints = { ...video };
    let last: VideoFrame | null = null;
    let lastAt = 0;
    let pending = 0;
    const write = (frame: VideoFrame) => {
      // the encoder is behind: this frame is skipped, not queued
      if (pending > 1) {
        frame.close();
        return;
      }
      pending++;
      writer
        .write(frame)
        .catch(() => frame.close())
        .finally(() => pending--);
    };
    // a still screen sends no new frames: the last one again each second,
    // so someone joining late still sees it
    const keepAlive = setInterval(() => {
      if (last && performance.now() - lastAt > 900) {
        lastAt = performance.now();
        try {
          write(new VideoFrame(last, { timestamp: Math.round(lastAt * 1000) }));
        } catch {
          // the last frame is gone
        }
      }
    }, 500);
    const s: Share = {
      session: started.session,
      buffer: null,
      layout: null,
      sound: null,
      frame: (m) => {
        const L = s.layout;
        if (!s.buffer || !L || m.width * m.height * 4 > L.slotBytes) return;
        let marks: Uint32Array;
        let frame: VideoFrame;
        try {
          marks = new Uint32Array(s.buffer, 0, L.slots);
          if (marks[m.slot] !== m.seq) return;
          const data = new Uint8Array(s.buffer, L.header + m.slot * L.slotBytes, m.width * m.height * 4);
          lastAt = performance.now();
          frame = new VideoFrame(data, {
            format: "BGRX",
            codedWidth: m.width,
            codedHeight: m.height,
            timestamp: Math.round(lastAt * 1000),
            ...fit(m.width, m.height, box),
          });
        } catch {
          return;
        }
        // written over while it was read: dropped
        if (marks[m.slot] !== m.seq) {
          frame.close();
          return;
        }
        size = { w: m.width, h: m.height };
        last?.close();
        last = frame.clone();
        write(frame);
      },
      end: (fromApp) => {
        if (sharing !== s) return;
        s.sound?.end();
        sharing = null;
        clearInterval(keepAlive);
        last?.close();
        last = null;
        if (s.buffer) release(s.buffer);
        s.buffer = null;
        if (!fromApp) fire("screen_stop", { session: s.session });
        writer.close().catch(() => undefined);
        stopTrack();
        // the shared window was closed: the page ends the share as in a browser
        if (fromApp) gen.dispatchEvent(new Event("ended"));
      },
    };
    sharing = s;
    // the computer's sound, without this app's own (the call's voices)
    const tracks: MediaStreamTrack[] = [gen];
    if (picked.audio && opts.audio) {
      try {
        const sound = await startSound(s);
        if (sound) tracks.push(sound);
      } catch (e) {
        console.warn("[screen share] no sound", e);
      }
    }
    gen.contentHint = "detail";
    Object.defineProperties(gen, {
      stop: { value: () => s.end(false), configurable: true },
      getSettings: {
        value: (): MediaTrackSettings & Record<string, unknown> => {
          const d = fit(size.w, size.h, box);
          return {
            deviceId: "zrzur-screen",
            width: d.displayWidth,
            height: d.displayHeight,
            aspectRatio: d.displayWidth / d.displayHeight,
            frameRate: box.fps,
            resizeMode: "crop-and-scale",
            displaySurface: started.surface,
            logicalSurface: true,
            cursor: "always",
          };
        },
        configurable: true,
      },
      getCapabilities: {
        value: () => ({
          deviceId: "zrzur-screen",
          width: { min: 2, max: size.w },
          height: { min: 2, max: size.h },
          aspectRatio: { min: 1 / size.h, max: size.w },
          frameRate: { min: 1, max: 120 },
          resizeMode: ["none", "crop-and-scale"],
          displaySurface: started.surface,
          logicalSurface: true,
          cursor: ["always"],
        }),
        configurable: true,
      },
      getConstraints: { value: () => ({ ...constraints }), configurable: true },
      applyConstraints: {
        value: async (c: MediaTrackConstraints = {}) => {
          constraints = { ...c };
          box = { w: limit(c.width), h: limit(c.height), fps: limit(c.frameRate) || box.fps };
          fire("screen_rate", { session: s.session, fps: Math.round(box.fps) });
        },
        configurable: true,
      },
    });
    return new MediaStream(tracks);
  };
}
