/**
 * Where the main window opens, and how big. Plain numbers in and out, so it
 * is tested without Electron.
 */

export type Area = { x: number; y: number; width: number; height: number };

export type SavedPlace = {
  x: number;
  y: number;
  width: number;
  height: number;
  isMaximised: boolean;
};

/** The first size, like other desktop chat apps */
export const DEFAULT_SIZE = { width: 1280, height: 720 };
/** The narrowest the app's three columns fit in */
export const MIN_SIZE = { width: 940, height: 500 };
/** How much of a screen a new window may take at most */
const MAX_SHARE = 0.9;
/** Pixels of a window that must be on a screen for it to count as there */
const VISIBLE = 120;

const clamp = (n: number, low: number, high: number) => Math.min(Math.max(n, low), high);

/** The area two rectangles share */
function overlap(a: Area, b: Area) {
  const w = Math.min(a.x + a.width, b.x + b.width) - Math.max(a.x, b.x);
  const h = Math.min(a.y + a.height, b.y + b.height) - Math.max(a.y, b.y);
  return w > 0 && h > 0 ? { w, h } : undefined;
}

export function placeWindow(saved: SavedPlace | undefined, areas: Area[], primary: Area) {
  // a screen smaller than the minimum gets a smaller minimum
  const minWidth = Math.min(MIN_SIZE.width, Math.floor(primary.width * MAX_SHARE));
  const minHeight = Math.min(MIN_SIZE.height, Math.floor(primary.height * MAX_SHARE));

  const valid =
    saved &&
    [saved.x, saved.y, saved.width, saved.height].every(Number.isFinite) &&
    saved.width > 0 &&
    saved.height > 0;
  if (valid) {
    const rect = { x: saved.x, y: saved.y, width: saved.width, height: saved.height };
    // the screen it shares most with, and only if enough of its top shows
    // (the title bar must stay reachable)
    const top = { ...rect, height: Math.min(rect.height, 48) };
    const shown = (area: Area) => {
      const seen = overlap(top, area);
      return seen && seen.w >= Math.min(VISIBLE, rect.width) ? seen.w * seen.h : 0;
    };
    const home = areas
      .filter((area) => shown(area) > 0)
      .sort((a, b) => shown(b) - shown(a))[0];
    if (home) {
      const width = clamp(rect.width, minWidth, home.width);
      const height = clamp(rect.height, minHeight, home.height);
      return {
        minWidth,
        minHeight,
        width,
        height,
        x: clamp(rect.x, home.x - width + VISIBLE, home.x + home.width - VISIBLE),
        y: clamp(rect.y, home.y, home.y + home.height - 48),
        maximised: saved.isMaximised,
      };
    }
  }
  // first start, or the screen it was on is gone: the middle of the main one
  const width = clamp(DEFAULT_SIZE.width, minWidth, Math.floor(primary.width * MAX_SHARE));
  const height = clamp(DEFAULT_SIZE.height, minHeight, Math.floor(primary.height * MAX_SHARE));
  return {
    minWidth,
    minHeight,
    width,
    height,
    x: Math.round(primary.x + (primary.width - width) / 2),
    y: Math.round(primary.y + (primary.height - height) / 2),
    maximised: Boolean(valid && saved.isMaximised),
  };
}
