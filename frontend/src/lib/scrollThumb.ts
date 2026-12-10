/** The main scroll areas' own `scroll-thumb` (#671): where it sits, how a drag scrolls, and its rubber band at the top
 *  and the end (#675). */

/** It fades out this long after the last scroll or pointer move. */
export const FADE_AFTER_MS = 1000;
/** Its gap to the scroller's edges, and its shortest length. */
export const INSET = 3;
/** Its gap to the top and the end inside a rounded box (the issue page's 16px `rounded-2xl`), so the box's corners never
 *  clip it. */
export const CORNER_INSET = 16;
export const MIN_THUMB = 24;
// Fractional scroll positions never quite reach the end.
const SLACK = 1;

export type Edge = "top" | "end";
/** A scroller's `scrollTop`, `scrollHeight` and `clientHeight`. */
export type Metrics = { top: number; height: number; view: number };

/** The edge the scroller stands at, or null in the middle or when nothing overflows. */
export function edgeOf(m: Metrics): Edge | null {
  if (m.height - m.view <= SLACK) return null;
  if (m.top <= SLACK) return "top";
  if (m.height - m.view - m.top <= SLACK) return "end";
  return null;
}

/** The thumb's top and length, in px from the scroller's top, or null when nothing overflows. Its length is the visible
 *  share of the content. `ends` is its gap to the top and the end. */
export function thumbRect(m: Metrics, ends = INSET): { top: number; height: number } | null {
  const range = m.height - m.view;
  const track = m.view - 2 * ends;
  if (range <= SLACK || track <= 0) return null;
  const height = Math.min(track, Math.max(MIN_THUMB, (track * m.view) / m.height));
  const at = Math.min(1, Math.max(0, m.top / range));
  return { top: ends + (track - height) * at, height };
}

/** The `scrollTop` after dragging the thumb `dy` px from where the drag started (`m`). */
export function dragScroll(m: Metrics, dy: number, ends = INSET): number {
  const rect = thumbRect(m, ends);
  if (!rect) return m.top;
  const travel = m.view - 2 * ends - rect.height;
  const range = m.height - m.view;
  if (travel <= 0) return m.top;
  return Math.min(range, Math.max(0, m.top + (dy * range) / travel));
}

/** Where a drag of the thumb `dy` px from where it started (`m`) would take it past the top (negative) or the end
 *  (positive), in px of the thumb's travel; 0 within them. */
export function dragOver(m: Metrics, dy: number, ends = INSET): number {
  const rect = thumbRect(m, ends);
  if (!rect) return 0;
  const travel = m.view - 2 * ends - rect.height;
  const range = m.height - m.view;
  if (travel <= 0) return 0;
  const to = m.top * (travel / range) + dy;
  return to < 0 ? to : to > travel ? to - travel : 0;
}

// The rubber band (#675). Pushing on past the top or the end shortens the thumb against that edge and lets the content
// yield, both following how hard the hand pushes right now: nothing detects letting go. A push read well below its own
// recent level means the hand eased off or left, so the band lets go without waiting for the trackpad's momentum.

/** At most, the thumb loses half its length and the content yields 40px. */
export const BAND_SHRINK = 0.5;
export const BAND_SHIFT = 40;
/** One wheel event counts for at most this many px. */
export const WHEEL_CAP = 40;
/** The push's rate is smoothed over 60ms and its recent level over 250ms; what's drawn follows the push over 30ms and
 *  comes back over 60ms (about 0.25s after a clean stop, 0.4s as the trackpad's momentum fades). */
const FAST_MS = 60;
const SLOW_MS = 250;
const DRAW_MS = 30;
const BACK_MS = 60;
/** A push rate (px/s) yields this many seconds of it; a drag past the limit counts twice its px. Then `PUSH_SCALE` px
 *  of push is about two thirds of the way. */
const REACH_S = 0.08;
const DRAG_GAIN = 2;
const PUSH_SCALE = 80;
/** Below this the band is at rest. */
const REST = 0.001;

/** The band's running state: the push's smoothed rate and its recent level (px/s), and what's drawn (0 at rest, toward 1
 *  at the most). */
export type Band = { rate: number; slow: number; n: number };
export const BAND_AT_REST: Band = { rate: 0, slow: 0, n: 0 };
/** One frame's input: the wheel px pushing on past the edge the scroller stands at (`push`), how far a drag of the thumb
 *  is past the limit (`drag`, px of the thumb), and how far the scroll itself went past it (`over`, Safari's own
 *  bounce). */
export type BandInput = { push: number; drag: number; over: number };

// A low-pass step, the same at any frame rate.
const ease = (from: number, to: number, dt: number, tau: number) => from + (to - from) * (1 - Math.exp(-dt / tau));
const smoothstep = (x: number) => {
  const t = Math.min(1, Math.max(0, x));
  return t * t * (3 - 2 * t);
};

/** The band `dt` ms later, after `input`. */
export function bandStep(b: Band, dt: number, input: BandInput): Band {
  if (dt <= 0) return b;
  const rate = ease(b.rate, (input.push * 1000) / dt, dt, FAST_MS);
  const slow = ease(b.slow, rate, dt, SLOW_MS);
  // How much of the push still counts: all of it while the hand keeps it up, none once it's well below its recent level.
  const held = slow < 1 ? 1 : smoothstep((rate / slow - 0.4) / 0.45);
  const push = rate * REACH_S * held + Math.abs(input.drag) * DRAG_GAIN + Math.max(0, input.over);
  const to = 1 - Math.exp(-Math.pow(push / PUSH_SCALE, 1.5));
  return { rate, slow, n: ease(b.n, to, dt, to >= b.n ? DRAW_MS : BACK_MS) };
}

/** Whether the band has come back and nothing is moving it. */
export function bandAtRest(b: Band): boolean {
  return b.n < REST && b.rate < 1;
}

/** The thumb's rect (`r`) shortened by the band (`n`) against the edge it pushes on, never below half its length. */
export function bandThumb(r: { top: number; height: number }, n: number, edge: Edge): { top: number; height: number } {
  const height = r.height * (1 - BAND_SHRINK * Math.min(1, Math.max(0, n)));
  return { top: edge === "end" ? r.top + r.height - height : r.top, height };
}

/** How far the content yields (px, up at the end, down at the top), less what the scroll's own bounce already moved it
 *  (`over`); 0 below one px. */
export function bandShift(n: number, edge: Edge, over = 0): number {
  const px = Math.max(0, BAND_SHIFT * Math.min(1, Math.max(0, n)) - Math.max(0, over));
  if (px < 1) return 0;
  return edge === "end" ? -px : px;
}

/** A wheel event's px (lines count 16, pages a view), each event capped at `WHEEL_CAP`. */
export function wheelPx(e: { deltaY: number; deltaMode: number }, view: number): number {
  const px = e.deltaMode === 1 ? e.deltaY * 16 : e.deltaMode === 2 ? e.deltaY * view : e.deltaY;
  return Math.max(-WHEEL_CAP, Math.min(WHEEL_CAP, px));
}

/** Whether a wheel `dy` pushes on past the edge the scroller stands at. */
export function pushesOn(edge: Edge | null, dy: number): boolean {
  return (edge === "top" && dy < 0) || (edge === "end" && dy > 0);
}
