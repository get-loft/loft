// Live work shows a Delivery waiting for the design (#682): its amber state line, the waiting tickets' segments in
// `you`, and no buttons of the wait (its title opens the spec), in jsdom against a fake API.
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
// The stream opens at once, so Live work reads.
class OpenSource {
  onopen: (() => void) | null = null;
  constructor() {
    setTimeout(() => this.onopen?.(), 0);
  }
  addEventListener() {}
  removeEventListener() {}
  close() {}
}
Object.assign(globalThis, { matchMedia, EventSource: OpenSource, ResizeObserver: class { observe() {} unobserve() {} disconnect() {} } });

const ticket = (number: number, state: string) => ({ number, title: `T${number}`, state, skipped: "" });
const delivery = (spec: number, over: object) => ({
  state: "running", started: true, agent_id: null, agent_name: null, pr: 7, can_pause: true, can_resume: false, can_reopen: false,
  repo: "octo/orderdesk", spec, standalone: false, title: `Spec ${spec}`, issue_id: `spec-${spec}`, project: "orderdesk", created_at: "2026-12-01T10:00:00Z", steps: [], ...over,
});
const live = {
  deliveries: [
    delivery(970, {
      state_line: { tone: "needs_you", text: "Needs you: #971 and #973 wait for your design approval" },
      tickets: [ticket(972, "closed"), ticket(971, "open"), ticket(973, "open")],
      design_wait: { tickets: ["#971", "#973"], numbers: [971, 973], holds: true, designer: { agent_id: "iris", agent_name: "Iris" } },
    }),
    delivery(980, {
      state_line: { tone: "running", text: "Running." },
      tickets: [ticket(981, "started"), ticket(982, "open")],
      design_wait: { tickets: ["#982"], numbers: [982], holds: false, designer: null },
      steps: [{ agent_id: "dev", agent_name: "Dev", ticket: 981, title: "T981", what: null, since: "2026-12-10T09:00:00Z" }],
    }),
  ],
  outside: [],
  idle: [],
};
globalThis.fetch = (async (url: string) => new Response(JSON.stringify(url.endsWith("/deliveries/live") ? live : []), { status: 200 })) as typeof fetch;

let vite: ViteDevServer;
before(async () => {
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
});
after(() => { vite.close(); dom.window.close(); });

test("a Delivery held by the design shows its amber line and its waiting tickets in `you`, with no wait buttons", async () => {
  const { createRoot } = await import("react-dom/client");
  const { MemoryRouter } = await vite.ssrLoadModule("/test/withRouter.ts");
  const { LiveWork } = await vite.ssrLoadModule("/src/pages/home/LiveWork.tsx");
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  act(() => root.render(h(MemoryRouter, null, h(LiveWork, {}))));
  await act(() => new Promise((r) => setTimeout(r, 150)));
  try {
    const rows = [...div.querySelectorAll("[data-live-delivery]")];
    assert.equal(rows.length, 2);
    const [held, running] = rows;
    const line = held.querySelector("[data-delivery-state]")!;
    assert.equal(line.textContent, "Needs you: #971 and #973 wait for your design approval");
    assert.ok(line.className.includes("text-warn"));
    const segs = (row: Element) => [...row.querySelectorAll('[role="img"] i')].map((i) => i.className.match(/bg-(good|accent|info|warn|ink-600)/)?.[1]);
    assert.deepEqual(segs(held), ["good", "warn", "warn"]);
    assert.equal(held.querySelector("[data-skip-design]"), null, "no buttons of the wait");
    assert.equal(held.querySelector('a[href="/issues/spec-970"]')!.textContent, "Spec 970", "the title opens the spec");
    // Another ticket built: no line (it runs), its waiting ticket still in `you`.
    assert.equal(running.querySelector("[data-delivery-state]"), null);
    assert.deepEqual(segs(running), ["accent", "warn"]);
  } finally {
    act(() => root.unmount());
  }
});
