/** The main scroll areas' own `scroll-thumb` (#671): where it sits, how a drag scrolls, and when it squashes. */

/** How far it squashes against the edge it hit (about 15%), and how long its elastic spring back takes. */
export const SQUASH = 0.85;
export const SPRING_MS = 420;
/** It fades out this long after the last scroll or pointer move. */
export const FADE_AFTER_MS = 1000;
/** Its gap to the scroller's edges, and its shortest length. */
export const INSET = 3;
/** Its gap to the top and the end inside a rounded box (the issue page's 16px `rounded-2xl`), so the box's corners never
 *  clip it. */
export const CORNER_INSET = 16;
export const MIN_THUMB = 24;
/** A wheel push against the limit squashes it again when it comes this long after the previous wheel event (a new
 *  push, not the same gesture or its momentum). */
export const PUSH_GAP_MS = 200;
// Fractional scroll positions never quite reach the end.
const SLACK = 1;

export type Edge = "top" | "end";
/** A scroller's `scrollTop`, `scrollHeight` and `clientHeight`. */
export type Metrics = { top: number; height: number; view: number };
/** A squash: the scale it starts from and the edge it stays anchored to. */
export type Squash = { scale: number; origin: "top" | "bottom" };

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

function squash(edge: Edge): Squash {
  return { scale: SQUASH, origin: edge === "top" ? "top" : "bottom" };
}

/** A scroll that reaches an edge it wasn't at squashes the thumb against it; in the middle, or with reduced motion, it
 *  doesn't. */
export function scrollSquash(was: Edge | null, now: Edge | null, reduced: boolean): Squash | null {
  if (reduced || !now || now === was) return null;
  return squash(now);
}

/** A wheel push (`dy`, as the event's deltaY) against the limit the scroller stands at squashes the thumb again, when it's a
 *  new push (`gapMs` since the previous wheel event); not with reduced motion. */
export function pushSquash(edge: Edge | null, dy: number, gapMs: number, reduced: boolean): Squash | null {
  if (reduced || !edge || gapMs < PUSH_GAP_MS) return null;
  if ((edge === "top" && dy < 0) || (edge === "end" && dy > 0)) return squash(edge);
  return null;
}
