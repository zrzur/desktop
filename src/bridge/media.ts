/**
 * Plain size arithmetic for screen sharing; no imports, so the tests
 * (test/bridge.test.mjs) load it as it is.
 */

const isNumber = (v: unknown): v is number => typeof v === "number" && Number.isFinite(v);

/** The size a constraint asks for: the smallest of max, ideal and exact */
export function limit(c: unknown): number {
  if (isNumber(c)) return c;
  if (!c || typeof c !== "object") return 0;
  const o = c as Record<string, unknown>;
  const v = [o.max, o.ideal, o.exact].filter((x): x is number => isNumber(x) && x > 0);
  return v.length ? Math.min(...v) : 0;
}

export const even = (v: number): number => Math.max(2, Math.floor(v / 2) * 2);

/** The display size of a w×h frame inside a box (0: no limit), never larger */
export function fit(
  w: number,
  h: number,
  box: { w: number; h: number },
): { displayWidth: number; displayHeight: number } {
  const scale = Math.min(1, box.w ? box.w / w : 1, box.h ? box.h / h : 1);
  return { displayWidth: even(w * scale), displayHeight: even(h * scale) };
}
