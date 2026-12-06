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
