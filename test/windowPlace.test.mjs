import assert from "node:assert/strict";
import test from "node:test";

import { MIN_SIZE, placeWindow } from "../src/native/windowPlace.ts";

const MAIN = { x: 0, y: 25, width: 1920, height: 1055 };
const LEFT = { x: -1920, y: 0, width: 1920, height: 1080 };

test("first start: 1280×720 in the middle of the main screen, never under 940×500", () => {
  const p = placeWindow(undefined, [MAIN], MAIN);
  assert.deepEqual([p.width, p.height], [1280, 720]);
  assert.equal(p.x, 320);
  assert.equal(p.y, 25 + Math.round((1055 - 720) / 2));
  assert.deepEqual([p.minWidth, p.minHeight], [MIN_SIZE.width, MIN_SIZE.height]);
});

test("a small screen: the window and its minimum shrink to fit it", () => {
  const small = { x: 0, y: 0, width: 1024, height: 600 };
  const p = placeWindow(undefined, [small], small);
  assert.ok(p.width <= 1024 * 0.9 && p.height <= 600 * 0.9);
  assert.ok(p.minWidth <= p.width && p.minHeight <= p.height);
});

test("the place it had comes back, also on a screen to the left (negative x), maximised too", () => {
  const p = placeWindow({ x: -1500, y: 100, width: 1200, height: 800, isMaximised: true }, [MAIN, LEFT], MAIN);
  assert.deepEqual([p.x, p.y, p.width, p.height, p.maximised], [-1500, 100, 1200, 800, true]);
});

test("a screen that is gone: back to the middle of the main one", () => {
  const p = placeWindow({ x: 5000, y: 3000, width: 1200, height: 800, isMaximised: false }, [MAIN], MAIN);
  assert.deepEqual([p.width, p.height], [1280, 720]);
  assert.equal(p.x, 320);
});

test("a saved size below the minimum or a title bar off the top is put right", () => {
  const p = placeWindow({ x: 100, y: -500, width: 300, height: 300, isMaximised: false }, [MAIN], MAIN);
  // the title bar off the top doesn't count as on the screen: the middle again
  assert.deepEqual([p.width, p.height], [1280, 720]);
  const q = placeWindow({ x: 100, y: 100, width: 300, height: 300, isMaximised: false }, [MAIN], MAIN);
  assert.deepEqual([q.width, q.height], [940, 500]);
});
