// Files attached in the chat (#1260): a sent one shows as its name and size, a link that downloads it; one in the
// composer shows the same, with why it was refused when the server said no.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h, type ReactNode } from "react";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "MouseEvent", "localStorage", "matchMedia", "getComputedStyle"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });
Object.assign(globalThis, { EventSource: class { addEventListener() {} removeEventListener() {} close() {} }, ResizeObserver: class { observe() {} unobserve() {} disconnect() {} } });
globalThis.fetch = (async (url: string) => new Response(JSON.stringify(/\/api\/(issues|agents|repos|deliveries\/summary)$/.test(url) ? [] : { ok: true }), { status: 200 })) as typeof fetch;

let vite: ViteDevServer;
let MessageRow: (p: object) => ReactNode;
let AttachmentTile: (p: object) => ReactNode;
let MemoryRouter: (p: object) => ReactNode;
let createRoot: typeof import("react-dom/client").createRoot;
before(async () => {
  ({ createRoot } = await import("react-dom/client"));
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
  ({ MessageRow } = await vite.ssrLoadModule("/src/pages/agents/Chat.tsx"));
  ({ AttachmentTile } = await vite.ssrLoadModule("/src/components/AttachmentTile.tsx"));
  ({ MemoryRouter } = await vite.ssrLoadModule("/test/withRouter.ts"));
});
after(() => vite.close());

const dev = { id: "dev", name: "Kiln Dev", avatar: { svg: "" }, role: "dev", project: "shop" };
const noop = () => {};
const LOG = "2f1c4a8e-1d7b-4c43-9a43-0f6f0d7c1a11.log";

function draw(node: ReactNode) {
  const div = document.body.appendChild(document.createElement("div"));
  act(() => createRoot(div).render(h(MemoryRouter, null, node)));
  return div;
}

test("a sent file shows its name and size as a link that downloads it under its own name, no preview", () => {
  const m = { id: 9, agent_id: "dev", role: "user", kind: "text", content: "why does checkout fail?", meta: { files: [{ file: LOG, name: "checkout.log", size: 48_200 }] }, created_at: "2026-12-18T09:30:00Z" };
  const div = draw(h(MessageRow, { m, agent: dev, agents: [dev], grill: null, onClearWith: async () => {}, onReply: noop, onCopy: noop, onJump: noop }));
  const a = div.querySelector<HTMLAnchorElement>(`a[href="/api/agents/dev/uploads/${LOG}"]`)!;
  assert.ok(a, "a link to the stored file");
  assert.equal(a.getAttribute("download"), "checkout.log");
  assert.equal(a.textContent, "checkout.log48 KB");
  assert.equal(div.querySelector("img, video"), null);
});

test("in the composer a file shows its name and size, spins while it uploads, and says why it was refused", () => {
  const tile = (a: object) => draw(h(AttachmentTile, { a: { key: "k", preview: "", name: "app.log", size: 1200, ...a }, onRemove: noop, onMissing: noop }));
  assert.equal(tile({}).querySelector('[aria-label="Uploading file"]') !== null, true);
  const done = tile({ file: LOG });
  assert.equal(done.textContent, "app.log1.2 KB");
  assert.ok(done.querySelector('button[aria-label="Remove app.log"]'));
  const refused = tile({ error: "a .log file must be text (UTF-8, no NUL bytes)" });
  assert.equal(refused.textContent, "app.loga .log file must be text (UTF-8, no NUL bytes)");
  assert.equal(refused.querySelector('[aria-label="Uploading file"]'), null);
  // The reason wraps in full, never cut to a tooltip: touch and keyboard users read it too.
  const reason = [...refused.querySelectorAll("span")].find((s) => s.textContent?.startsWith("a .log file"))!;
  assert.equal(reason.closest(".truncate"), null);
  assert.equal(refused.querySelector("[title]"), null);
});
