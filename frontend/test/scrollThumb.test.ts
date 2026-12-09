// The main scroll areas' own `scroll-thumb` (#671): where it sits, how a drag scrolls, and when it squashes.
import { test } from "node:test";
import assert from "node:assert/strict";
import { CORNER_INSET, dragScroll, edgeOf, INSET, MIN_THUMB, pushSquash, PUSH_GAP_MS, scrollSquash, SPRING_MS, SQUASH, thumbRect } from "../src/lib/scrollThumb.ts";

// 1000px of content in a 400px view.
const at = (top: number) => ({ top, height: 1000, view: 400 });

test("the scroller stands at the top, at the end, or in the middle; nothing overflowing has no edge", () => {
  assert.equal(edgeOf(at(0)), "top");
  assert.equal(edgeOf(at(600)), "end");
  // Fractional positions a hair short of the end still count.
  assert.equal(edgeOf(at(599.5)), "end");
  assert.equal(edgeOf(at(300)), null);
  assert.equal(edgeOf({ top: 0, height: 400, view: 400 }), null);
  // Safari's rubber band briefly goes past the top.
  assert.equal(edgeOf(at(-12)), "top");
});

test("the thumb's length is the visible share and its place the scroll position, 3px from the ends", () => {
  // Track 394px; 40% of it visible.
  assert.deepEqual(thumbRect(at(0)), { top: INSET, height: (394 * 400) / 1000 });
  const end = thumbRect(at(600))!;
  assert.equal(end.top + end.height, 400 - INSET);
  const mid = thumbRect(at(300))!;
  assert.equal(mid.top, INSET + (394 - mid.height) / 2);
  // Long content keeps a thumb you can grab; nothing overflowing has none.
  assert.equal(thumbRect({ top: 0, height: 100000, view: 400 })!.height, MIN_THUMB);
  assert.equal(thumbRect({ top: 0, height: 400, view: 400 }), null);
});

test("dragging the thumb scrolls by the content's share, and stops at the ends", () => {
  const travel = 394 - (394 * 400) / 1000;
  assert.equal(dragScroll(at(0), travel / 2), 300);
  assert.equal(dragScroll(at(300), -travel), 0);
  assert.equal(dragScroll(at(300), travel * 3), 600);
});

test("in a rounded box the thumb keeps clear of the corners at both ends, and drags the same way", () => {
  assert.equal(CORNER_INSET, 16);
  const track = 400 - 2 * CORNER_INSET;
  assert.deepEqual(thumbRect(at(0), CORNER_INSET), { top: CORNER_INSET, height: (track * 400) / 1000 });
  const end = thumbRect(at(600), CORNER_INSET)!;
  assert.equal(end.top + end.height, 400 - CORNER_INSET);
  const travel = track - (track * 400) / 1000;
  assert.equal(dragScroll(at(0), travel / 2, CORNER_INSET), 300);
});

test("reaching the top or the end squashes the thumb about 15% against that edge", () => {
  assert.equal(SQUASH, 0.85);
  assert.equal(SPRING_MS, 420);
  assert.deepEqual(scrollSquash(null, "end", false), { scale: 0.85, origin: "bottom" });
  assert.deepEqual(scrollSquash(null, "top", false), { scale: 0.85, origin: "top" });
  // Straight from one end to the other (Home, End).
  assert.deepEqual(scrollSquash("top", "end", false), { scale: 0.85, origin: "bottom" });
});

test("in the middle, or staying at the edge it already stood at, the thumb doesn't squash", () => {
  assert.equal(scrollSquash(null, null, false), null);
  assert.equal(scrollSquash("top", null, false), null);
  assert.equal(scrollSquash("end", "end", false), null);
});

test("pushing on past the limit squashes it again, once per push", () => {
  assert.deepEqual(pushSquash("end", 40, 500, false), { scale: 0.85, origin: "bottom" });
  assert.deepEqual(pushSquash("top", -3, PUSH_GAP_MS, false), { scale: 0.85, origin: "top" });
  // The same gesture's next events, or its momentum, don't.
  assert.equal(pushSquash("end", 40, 16, false), null);
  // Scrolling away from the edge, or in the middle, isn't a push.
  assert.equal(pushSquash("end", -40, 500, false), null);
  assert.equal(pushSquash("top", 40, 500, false), null);
  assert.equal(pushSquash(null, 40, 500, false), null);
  assert.equal(pushSquash("end", 0, 500, false), null);
});

test("with reduced motion the thumb never squashes", () => {
  assert.equal(scrollSquash(null, "end", true), null);
  assert.equal(scrollSquash("end", "top", true), null);
  assert.equal(pushSquash("end", 40, 500, true), null);
  assert.equal(pushSquash("top", -40, 500, true), null);
});
