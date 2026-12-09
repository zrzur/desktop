// The page bridge's size arithmetic for screen sharing (src/bridge/media.ts,
// loaded as it is: Node strips the types)
import assert from "node:assert/strict";
import { test } from "node:test";

import { even, fit, limit } from "../src/bridge/media.ts";

test("a constraint asks for the smallest of max, ideal and exact", () => {
  assert.equal(limit(720), 720);
  assert.equal(limit({ ideal: 1080, max: 720 }), 720);
  assert.equal(limit({ exact: 480, ideal: 1080 }), 480);
  assert.equal(limit({ min: 360 }), 0);
  assert.equal(limit({ ideal: -5 }), 0);
  assert.equal(limit(undefined), 0);
  assert.equal(limit("720"), 0);
});

test("sizes stay even and at least 2", () => {
  assert.equal(even(1281), 1280);
  assert.equal(even(1), 2);
  assert.equal(even(0), 2);
});

test("a frame fits its box and is never made larger", () => {
  assert.deepEqual(fit(1920, 1080, { w: 1280, h: 720 }), { displayWidth: 1280, displayHeight: 720 });
  assert.deepEqual(fit(1920, 1080, { w: 640, h: 0 }), { displayWidth: 640, displayHeight: 360 });
  assert.deepEqual(fit(1280, 720, { w: 1920, h: 1080 }), { displayWidth: 1280, displayHeight: 720 });
  assert.deepEqual(fit(2560, 1440, { w: 0, h: 0 }), { displayWidth: 2560, displayHeight: 1440 });
  // a tall window: its height decides
  assert.deepEqual(fit(1000, 2000, { w: 1280, h: 720 }), { displayWidth: 360, displayHeight: 720 });
});
