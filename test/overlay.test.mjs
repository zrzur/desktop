// The overlay bridge (src/bridge/overlay.ts): what the page says reaches the
// app once, "no call" included.
import assert from "node:assert/strict";
import { registerHooks } from "node:module";
import { test } from "node:test";

// the bridge imports its siblings without ".ts", as its bundler allows
registerHooks({
  resolve(specifier, context, next) {
    if (specifier.startsWith("./") && !/\.\w+$/.test(specifier)) {
      return next(`${specifier}.ts`, context);
    }
    return next(specifier, context);
  },
});

const calls = [];
globalThis.window = {
  __TAURI_INTERNALS__: {
    invoke: (cmd, args) => {
      calls.push([cmd, args]);
      return Promise.resolve(null);
    },
  },
};

const { overlay } = await import("../src/bridge/overlay.ts");
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

test("a new page's first 'no call' reaches the app, then the same is not sent again", async () => {
  // the app may still hold the call of the page before a reload
  overlay.update(null);
  assert.deepEqual(calls, [["overlay", { op: "update", args: null }]]);
  await wait(120);
  overlay.update(null);
  await wait(120);
  assert.equal(calls.length, 1);

  const call = { channel: "Room", people: [{ id: "a", name: "A", speaking: true }] };
  overlay.update(call);
  await wait(120);
  assert.equal(calls.length, 2);
  assert.equal(calls[1][1].args.people[0].speaking, true);

  // leaving: "no call" again
  overlay.update(null);
  await wait(120);
  assert.deepEqual(calls[2], ["overlay", { op: "update", args: null }]);
});

test("notifications and the chat reach the app; the same chat is sent once", async () => {
  calls.length = 0;
  overlay.notify({ title: "Sam", body: 7, channel: "c1", avatar: { bad: true } });
  assert.deepEqual(calls[0], [
    "overlay",
    { op: "notify", args: { title: "Sam", body: "7", avatar: "", channel: "c1" } },
  ]);
  const view = { channel: "c1", title: "Sam", canSend: true, messages: [] };
  overlay.chat(view);
  overlay.chat({ ...view });
  assert.equal(calls.filter((c) => c[1].op === "chat").length, 1);
  overlay.chat(null);
  assert.deepEqual(calls.at(-1), ["overlay", { op: "chat", args: null }]);
});

test("actions from the app reach the page's listeners until they stop", async () => {
  const { installOverlay } = await import("../src/bridge/overlay.ts");
  installOverlay();
  const seen = [];
  const stop = overlay.onAction((a) => seen.push(a.type));
  globalThis.window.__zrzurOverlay.action({ type: "toggleMute" });
  globalThis.window.__zrzurOverlay.action("nonsense");
  stop();
  globalThis.window.__zrzurOverlay.action({ type: "leave" });
  assert.deepEqual(seen, ["toggleMute"]);
});

test("only JPEG stills go to the app, and the call keeps its tiles and game", async () => {
  calls.length = 0;
  overlay.frames({ a: "data:image/jpeg;base64,AAAA", b: "javascript:alert(1)", c: 7 });
  assert.deepEqual(calls, [["overlay", { op: "frames", args: { a: "data:image/jpeg;base64,AAAA" } }]]);
  calls.length = 0;
  overlay.frames({ b: "nope" });
  assert.equal(calls.length, 0);
  overlay.update({
    channel: "Gaming",
    server: "Jamers",
    people: [],
    tiles: [{ id: "u:camera", person: "u", name: "U", kind: "evil", watching: "yes" }],
    playing: { name: "Overwatch 2", since: Number.NaN, picture: 5 },
  });
  await new Promise((r) => setTimeout(r, 150));
  const sent = calls.find((c) => c[1].op === "update")[1].args;
  assert.equal(sent.server, "Jamers");
  assert.deepEqual(sent.tiles, [
    { id: "u:camera", person: "u", name: "U", kind: "camera", watching: false, me: false },
  ]);
  assert.deepEqual(sent.playing, { name: "Overwatch 2", since: 0, picture: "" });
});
