// Live work, the Live view and Needs you render when `GET /api/deliveries/live` comes back without its lists (#1254):
// a 200 that isn't JSON reads as `{}`, and Home went down on `work.deliveries.length`. In jsdom against a stubbed API.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h } from "react";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "MouseEvent", "localStorage", "getComputedStyle", "requestAnimationFrame", "cancelAnimationFrame"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });
const matchMedia = (query: string) => ({ matches: false, media: query, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {} });
Object.assign(dom.window, { matchMedia });
Object.assign(globalThis, { matchMedia, EventSource: class { constructor() { setTimeout(() => (this as any).onopen?.(), 0); } addEventListener() {} removeEventListener() {} close() {} }, ResizeObserver: class { observe() {} unobserve() {} disconnect() {} } });

/** What `/api/deliveries/live` answers: a body as text, with a 200. Every other read is an empty list. */
let live = "";
globalThis.fetch = (async (url: string) => {
  const body = String(url).startsWith("/api/deliveries/live") ? live : "[]";
  return new Response(body, { status: 200 });
}) as typeof fetch;

let vite: ViteDevServer;
before(async () => {
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
});
after(() => { vite.close(); dom.window.close(); });

async function render(file: string, name: string) {
  const { createRoot } = await import("react-dom/client");
  const { MemoryRouter } = await vite.ssrLoadModule("/test/withRouter.ts");
  const mod = await vite.ssrLoadModule(file);
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  const errors: unknown[] = [];
  const onError = (e: ErrorEvent) => { errors.push(e.error); e.preventDefault(); };
  dom.window.addEventListener("error", onError);
  try {
    act(() => root.render(h(MemoryRouter, null, h(mod[name]))));
    await act(() => new Promise((r) => setTimeout(r, 200)));
    return { text: div.textContent ?? "", errors };
  } finally {
    act(() => root.unmount());
    div.remove();
    dom.window.removeEventListener("error", onError);
  }
}

const REPLIES: [string, string][] = [
  ["a 200 that isn't JSON", "<html>proxy page</html>"],
  ["an empty object", "{}"],
  ["deliveries only", JSON.stringify({ deliveries: [] })],
  ["no idle", JSON.stringify({ deliveries: [], outside: [{ agent_id: "a1", agent_name: "Dev", what: "Reading", since: null }] })],
];
for (const [what, body] of REPLIES) {
  test(`Live work shows its empty state for ${what}`, async () => {
    live = body;
    const { text, errors } = await render("/src/pages/home/LiveWork.tsx", "LiveWork");
    assert.deepEqual(errors, []);
    assert.match(text, /No Delivery is running\./);
  });
}

test("Needs you's empty list counts no Delivery for an empty object", async () => {
  live = "{}";
  const { text, errors } = await render("/src/pages/NeedsYou.tsx", "NothingNeedsYou");
  assert.deepEqual(errors, []);
  assert.match(text, /Nothing needs you\./);
  assert.doesNotMatch(text, /Loading what's running/);
});

test("the Live view renders for an empty object", async () => {
  live = "{}";
  const { text, errors } = await render("/src/pages/LiveView.tsx", "default");
  assert.deepEqual(errors, []);
  assert.ok(text.length > 0, "something rendered");
});
