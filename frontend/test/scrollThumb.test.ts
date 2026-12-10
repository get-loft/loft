// The main scroll areas' own `scroll-thumb` (#671): where it sits, how a drag scrolls, and its rubber band (#675).
import { test } from "node:test";
import assert from "node:assert/strict";
import { BAND_AT_REST, BAND_SHIFT, BAND_SHRINK, bandAtRest, bandShift, bandStep, bandThumb, CORNER_INSET, dragOver, dragScroll, edgeOf, INSET, MIN_THUMB, pushesOn, thumbRect, wheelPx, WHEEL_CAP, type Band, type BandInput } from "../src/lib/scrollThumb.ts";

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

test("dragging the thumb past the top or the end tells how far, in px of its travel", () => {
  const travel = 394 - (394 * 400) / 1000;
  assert.ok(Math.abs(dragOver(at(600), 30) - 30) < 1e-9);
  assert.equal(dragOver(at(0), -12), -12);
  // From the middle, only the part past the limit counts.
  assert.ok(Math.abs(dragOver(at(300), travel) - travel / 2) < 1e-9);
  assert.equal(dragOver(at(300), 20), 0);
  assert.equal(dragOver({ top: 0, height: 400, view: 400 }, 50), 0);
});

test("a push is a wheel toward the edge the scroller stands at; each event counts for at most 40px", () => {
  assert.ok(pushesOn("end", 3));
  assert.ok(pushesOn("top", -3));
  assert.ok(!pushesOn("end", -3));
  assert.ok(!pushesOn("top", 3));
  // Just scrolling in the middle isn't one.
  assert.ok(!pushesOn(null, 3));
  assert.equal(WHEEL_CAP, 40);
  assert.equal(wheelPx({ deltaY: 120, deltaMode: 0 }, 400), 40);
  assert.equal(wheelPx({ deltaY: -7, deltaMode: 0 }, 400), -7);
  assert.equal(wheelPx({ deltaY: 1, deltaMode: 1 }, 400), 16);
});

test("the shortened thumb stays against the edge it pushes on, never below half its length", () => {
  const r = { top: 200, height: 100 };
  assert.deepEqual(bandThumb(r, 0, "end"), r);
  assert.deepEqual(bandThumb(r, 0.5, "end"), { top: 225, height: 75 });
  assert.deepEqual(bandThumb(r, 0.5, "top"), { top: 200, height: 75 });
  assert.equal(BAND_SHRINK, 0.5);
  assert.deepEqual(bandThumb(r, 3, "end"), { top: 250, height: 50 });
});

test("the content yields up at the end and down at the top, at most 40px, less what the scroll's own bounce moved it", () => {
  assert.equal(BAND_SHIFT, 40);
  assert.equal(bandShift(0.5, "end"), -20);
  assert.equal(bandShift(0.5, "top"), 20);
  assert.equal(bandShift(2, "top"), 40);
  assert.equal(bandShift(0.5, "end", 15), -5);
  assert.equal(bandShift(0.5, "end", 30), 0);
  assert.equal(bandShift(0.01, "end"), 0);
});

// Runs the band at 60fps on each frame's input.
const FRAME = 1000 / 60;
function run(frames: number, input: (i: number) => Partial<BandInput>, from: Band = BAND_AT_REST): Band[] {
  const out: Band[] = [];
  let b = from;
  for (let i = 0; i < frames; i++) {
    const x = input(i);
    b = bandStep(b, FRAME, { push: x.push ?? 0, drag: x.drag ?? 0, over: x.over ?? 0 });
    out.push(b);
  }
  return out;
}

test("a steady push holds steady, and a harder one goes further without passing the most", () => {
  const light = run(30, () => ({ push: 3 }));
  const hard = run(30, () => ({ push: 40 }));
  const settledLight = light[light.length - 1].n;
  assert.ok(settledLight > 0.03 && settledLight < 0.5, `light ${settledLight}`);
  assert.ok(hard[hard.length - 1].n > settledLight * 1.5);
  assert.ok(hard.every((b) => b.n <= 1));
  // Settled: frame to frame it barely moves.
  for (let i = 20; i < 30; i++) assert.ok(Math.abs(light[i].n - light[i - 1].n) < 0.01);
  // It grows with every frame of the push, with no steps.
  for (let i = 1; i < 10; i++) assert.ok(hard[i].n > hard[i - 1].n);
});

test("easing off brings it back smoothly within about 0.4s, never past its place, never bouncing", () => {
  const pushed = run(30, () => ({ push: 20 }));
  const back = run(40, () => ({}), pushed[pushed.length - 1]);
  for (let i = 1; i < back.length; i++) assert.ok(back[i].n <= back[i - 1].n);
  assert.ok(back.every((b) => b.n >= 0));
  const at = (ms: number) => back[Math.round(ms / FRAME) - 1].n;
  assert.ok(at(100) > 0.1, "not snapping back");
  assert.ok(at(400) < 0.01, `still out at 400ms: ${at(400)}`);
  assert.ok(bandAtRest(back[back.length - 1]));
});

test("the trackpad's fading momentum after the fingers leave doesn't hold it out or squeeze it again", () => {
  const pushed = run(30, () => ({ push: 20 }));
  // Momentum: the deltas keep coming, fading over about half a second.
  const momentum = run(40, (i) => ({ push: 20 * Math.exp(-(i * FRAME) / 300) }), pushed[pushed.length - 1]);
  for (let i = 1; i < momentum.length; i++) assert.ok(momentum[i].n <= momentum[i - 1].n + 1e-9);
  const n = (ms: number) => momentum[Math.round(ms / FRAME) - 1].n;
  assert.ok(n(300) < pushed[pushed.length - 1].n / 2, `held by momentum: ${n(300)}`);
  assert.ok(n(550) < 0.03, `held by momentum: ${n(550)}`);
});

test("dragging the thumb past the limit follows how far, holds while held, and eases back once released", () => {
  const held = run(30, () => ({ drag: 20 }));
  const further = run(30, () => ({ drag: 40 }));
  assert.ok(held[held.length - 1].n > 0.2);
  assert.ok(further[further.length - 1].n > held[held.length - 1].n);
  for (let i = 20; i < 30; i++) assert.ok(Math.abs(held[i].n - held[i - 1].n) < 1e-3);
  const back = run(40, () => ({}), held[held.length - 1]);
  for (let i = 1; i < back.length; i++) assert.ok(back[i].n <= back[i - 1].n);
  const at = (ms: number) => back[Math.round(ms / FRAME) - 1].n;
  assert.ok(at(100) > 0.05, "not snapping back");
  assert.ok(at(500) < 0.02, `still out at 500ms: ${at(500)}`);
});

test("Safari's own bounce past the limit counts as a push", () => {
  const b = run(20, () => ({ over: 30 }));
  assert.ok(b[b.length - 1].n > 0.1);
});

test("with nothing pushing, the band stays at rest", () => {
  const b = run(10, () => ({}));
  assert.ok(b.every((x) => x.n === 0));
  assert.ok(bandAtRest(b[b.length - 1]));
});
