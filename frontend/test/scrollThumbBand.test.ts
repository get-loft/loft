// The scroll-thumb's rubber band in the component (#675): when a wheel pushes it, and when it never does. In jsdom over a
// stubbed scroller, with a fake clock and frames.
import { after, before, beforeEach, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h, type ReactNode } from "react";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Element", "Node", "Event", "getComputedStyle"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });

// The clock and the frames: `frames(n)` runs n frames of 1/60s.
let clock = 1000;
performance.now = () => clock;
let queued: FrameRequestCallback[] = [];
Object.assign(globalThis, {
  requestAnimationFrame: (cb: FrameRequestCallback) => queued.push(cb),
  cancelAnimationFrame: () => { queued = []; },
});
function frames(n: number, each?: () => void) {
  for (let i = 0; i < n; i++) {
    each?.();
    clock += 1000 / 60;
    const run = queued;
    queued = [];
    act(() => run.forEach((cb) => cb(clock)));
  }
}
// The desktop and reduced motion, as the media queries answer them.
let desktop = true;
let reduced = false;
(dom.window as any).matchMedia = (q: string) => ({ matches: q.includes("reduce") ? reduced : q.includes("min-width") ? desktop : false });

let vite: ViteDevServer;
let ScrollThumb: (p: object) => ReactNode;
let createRoot: typeof import("react-dom/client").createRoot;
before(async () => {
  ({ createRoot } = await import("react-dom/client"));
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
  ({ ScrollThumb } = await vite.ssrLoadModule("/src/components/ScrollThumb.tsx"));
});
after(() => vite.close());

let root: ReturnType<typeof createRoot> | null = null;
beforeEach(() => {
  if (root) act(() => root!.unmount());
  root = null;
  document.body.innerHTML = "";
  queued = [];
  desktop = true;
  reduced = false;
});

// 1000px of content in a 400px view, standing at `top`; `m` changes it the way the browser would.
function mount(top: number) {
  const m = { top, height: 1000, view: 400 };
  const scroller = document.createElement("div");
  Object.defineProperty(scroller, "scrollTop", { get: () => m.top, set: (v: number) => { m.top = v; } });
  Object.defineProperty(scroller, "scrollHeight", { get: () => m.height });
  Object.defineProperty(scroller, "clientHeight", { get: () => m.view });
  const host = document.createElement("div");
  document.body.append(scroller, host);
  root = createRoot(host);
  act(() => root!.render(h(ScrollThumb, { scroller })));
  const thumb = host.querySelector(".scroll-thumb") as HTMLElement;
  return { m, scroller, thumb };
}
const wheel = (el: HTMLElement, deltaY: number) => act(() => { el.dispatchEvent(new dom.window.WheelEvent("wheel", { deltaY, bubbles: true })); });
const scrolled = (el: HTMLElement) => act(() => { el.dispatchEvent(new dom.window.Event("scroll")); });
// jsdom has no PointerEvent nor pointer capture: a mouse event carrying the pointer's id stands in.
function pointer(el: HTMLElement, type: string, clientY: number) {
  const e = new dom.window.MouseEvent(type, { clientY, button: 0, bubbles: true, cancelable: true });
  Object.defineProperty(e, "pointerId", { value: 1 });
  act(() => { el.dispatchEvent(e); });
}
const band = (el: HTMLElement) => parseFloat(el.style.getPropertyValue("--band") || "0");
// The thumb at rest: the visible 40% of a 394px track.
const REST = (394 * 400) / 1000;

test("pushing on past the end shortens the thumb against it and moves the content up", () => {
  const { scroller, thumb } = mount(600);
  frames(20, () => wheel(scroller, 20));
  assert.equal(scroller.dataset.band, "1");
  assert.ok(band(scroller) < -10, `band ${band(scroller)}`);
  const height = parseFloat(thumb.style.height);
  assert.ok(height < REST * 0.9 && height >= REST / 2, `thumb ${height}`);
  // Against the end: its bottom stays 3px from it.
  assert.ok(Math.abs(parseFloat(thumb.style.top) + height - 397) < 1e-6);
  // Easing off brings both back.
  frames(40);
  assert.equal(scroller.dataset.band, undefined);
  assert.equal(scroller.style.getPropertyValue("--band"), "");
  assert.ok(Math.abs(parseFloat(thumb.style.height) - REST) < 1e-6);
});

test("with reduced motion nothing shortens or moves", () => {
  reduced = true;
  const { scroller, thumb } = mount(600);
  frames(20, () => wheel(scroller, 20));
  assert.equal(scroller.dataset.band, undefined);
  assert.equal(band(scroller), 0);
  // Never shortened (it may not even have been placed).
  assert.ok(!(parseFloat(thumb.style.height) < REST - 1e-6), `thumb ${thumb.style.height}`);
});

test("below the desktop width nothing shortens or moves", () => {
  desktop = false;
  const { scroller } = mount(600);
  frames(20, () => wheel(scroller, 20));
  assert.equal(scroller.dataset.band, undefined);
  assert.equal(band(scroller), 0);
});

test("the wheel that only reaches the end doesn't push; the ones after it do", () => {
  const { m, scroller } = mount(300);
  // Chrome scrolls a passive wheel before its handler runs: the handler already reads the end.
  m.top = 600;
  wheel(scroller, 40);
  for (let i = 0; i < 20; i++) {
    frames(1);
    assert.equal(scroller.dataset.band, undefined, `frame ${i}`);
  }
  frames(20, () => wheel(scroller, 20));
  assert.equal(scroller.dataset.band, "1");
});

test("while the content is out, the scroll height is held and pushing on keeps it out even if the height gave way", () => {
  const { m, scroller } = mount(600);
  frames(10, () => wheel(scroller, 20));
  assert.equal(scroller.dataset.band, "1");
  assert.equal(scroller.style.getPropertyValue("--band-floor"), "1000px");
  // A layer that sets the height moved with the content: the browser shortened the range and pulled the scroll back.
  m.height = 960;
  m.top = 560;
  scrolled(scroller);
  frames(30, () => wheel(scroller, 20));
  assert.equal(scroller.dataset.band, "1");
  assert.ok(band(scroller) < -10, `band ${band(scroller)}`);
});

test("keys and the app's own scrolls never push", () => {
  const { m, scroller } = mount(300);
  for (const key of ["End", "PageDown", "ArrowDown", " "]) act(() => { dom.window.dispatchEvent(new dom.window.KeyboardEvent("keydown", { key })); });
  m.top = 600;
  act(() => { scroller.dispatchEvent(new dom.window.Event("scroll")); });
  frames(20);
  assert.equal(scroller.dataset.band, undefined);
  assert.equal(band(scroller), 0);
});

test("scrolling away from the edge while the band is still out, then back toward it, doesn't push", () => {
  const { m, scroller, thumb } = mount(600);
  frames(10, () => wheel(scroller, 20));
  const pushed = band(scroller);
  assert.ok(pushed < -5, `band ${pushed}`);
  m.top = 300;
  scrolled(scroller);
  // Scrolling down in the middle, quickly, before the band is back.
  frames(8, () => {
    wheel(scroller, 20);
    m.top += 20;
    scrolled(scroller);
  });
  assert.ok(band(scroller) > pushed, `band grew to ${band(scroller)}`);
  frames(30);
  assert.equal(scroller.dataset.band, undefined);
  assert.equal(scroller.style.getPropertyValue("--band-floor"), "");
  assert.ok(Math.abs(parseFloat(thumb.style.height) - REST) < 1e-6);
});

for (const release of ["pointerup", "pointercancel"]) {
  test(`dragging the thumb past the end bands it while held, and ${release} lets it come back`, () => {
    const { m, scroller, thumb } = mount(600);
    (thumb as any).setPointerCapture = () => {};
    pointer(thumb, "pointerdown", 300);
    pointer(thumb, "pointermove", 330);
    frames(20);
    assert.equal(m.top, 600);
    assert.equal(scroller.dataset.band, "1");
    assert.ok(band(scroller) < -10, `band ${band(scroller)}`);
    // Held still, it stays out.
    frames(20);
    assert.equal(scroller.dataset.band, "1");
    pointer(thumb, release, 330);
    frames(40);
    assert.equal(scroller.dataset.band, undefined);
    assert.equal(band(scroller), 0);
    assert.equal(scroller.style.getPropertyValue("--band-floor"), "");
  });
}

test("a wheel over a dialog opened inside the scroller never pushes", () => {
  const { scroller } = mount(600);
  const dialog = document.createElement("div");
  dialog.setAttribute("role", "dialog");
  scroller.append(dialog);
  frames(20, () => wheel(dialog, 20));
  assert.equal(scroller.dataset.band, undefined);
  assert.equal(band(scroller), 0);
});
