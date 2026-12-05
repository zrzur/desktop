/**
 * Self-test (only when the app was started with ZRZUR_DESKTOP_SELFTEST):
 * what this web view gives the app on this system, written to a file by
 * the app (`selftest_report`). Used by the test scripts and CI smoke runs.
 */
import { invoke } from "./ipc";
import { globalKeys } from "./keys";

const has = (v: unknown) => typeof v !== "undefined" && v !== null;
const wait = (ms: number) => new Promise((ok) => setTimeout(ok, ms));
const reason = (e: unknown) => (e instanceof Error ? e.name : String(e));

export function installSelftest(): void {
  addEventListener("load", () =>
    setTimeout(async () => {
      const r: Record<string, unknown> = { url: location.href, userAgent: navigator.userAgent };
      const native = (window as unknown as { native?: Record<string, unknown> }).native ?? {};
      const config = (
        window as unknown as { desktopConfig?: { get(): { customFrame: boolean }; getAutostart(): Promise<boolean> } }
      ).desktopConfig;
      r.native = Object.keys(native).sort();
      r.desktopConfig = typeof config?.get === "function";
      r.notification = has(window.Notification) ? window.Notification.permission : "missing";
      // one real notice, as the app sends a message's (shown on screen)
      try {
        r.notificationKind = window.Notification.name;
        const n = new window.Notification("Zrzur", {
          body: "Self-test notification",
          tag: "selftest",
          silent: true,
          icon: "/assets/web/zrzur-pwa-512.png",
        });
        r.notificationShown = await new Promise((ok) => {
          n.addEventListener("show", () => ok(true));
          setTimeout(() => ok(false), 2000);
        });
      } catch (e) {
        r.notificationShown = `failed: ${reason(e)}`;
      }
      r.frame = {
        customFrame: config?.get().customFrame,
        titlebar: !!document.querySelector("[data-desktop-titlebar]"),
      };
      r.serviceWorker = "serviceWorker" in navigator;
      r.indexedDB = has(window.indexedDB);
      r.cryptoSubtle = has(window.crypto?.subtle);
      r.webAssembly = has(window.WebAssembly);
      r.audioContext = has(window.AudioContext);
      r.getDisplayMedia = !!navigator.mediaDevices?.getDisplayMedia;
      try {
        const pc = new RTCPeerConnection();
        pc.addTransceiver("audio");
        const offer = await pc.createOffer();
        r.webrtc = /opus/i.test(offer.sdp ?? "") ? "ok (opus)" : "ok";
        pc.close();
      } catch (e) {
        r.webrtc = `failed: ${reason(e)}`;
      }
      try {
        const d = await navigator.mediaDevices.enumerateDevices();
        r.devices = d.map((x) => x.kind).join(",") || "none";
      } catch (e) {
        r.devices = `failed: ${reason(e)}`;
      }
      try {
        const s = await navigator.mediaDevices.getUserMedia({ audio: true });
        r.microphone = "allowed";
        s.getTracks().forEach((t) => t.stop());
      } catch (e) {
        r.microphone = `failed: ${reason(e)}`;
      }
      try {
        r.keys = await globalKeys.status();
      } catch (e) {
        r.keys = `failed: ${reason(e)}`;
      }
      // keys pressed from outside during these seconds (the test presses F13/F14)
      try {
        const seen: string[] = [];
        const off = globalKeys.onEvent((a, d) => seen.push(a + (d ? "↓" : "↑")));
        r.keysOn = (await globalKeys.set({ talk: { code: "F13" }, toggleMute: { code: "F14" } })).state;
        await wait(3000);
        r.keysDuring = await globalKeys.status();
        await wait(3000);
        globalKeys.clear();
        off();
        r.keyEvents = seen.join(" ") || "none";
      } catch (e) {
        r.keyEvents = `failed: ${reason(e)}`;
      }
      try {
        r.autostart = await config?.getAutostart();
      } catch (e) {
        r.autostart = `failed: ${reason(e)}`;
      }
      invoke("selftest_report", { report: r }).catch(() => undefined);
    }, 4000),
  );
}
