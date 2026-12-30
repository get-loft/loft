// A long message of the user's is cut past about 8 lines (#1224): its last lines fade, and Show all under the bubble
// opens it in place. Short ones, and ones just over the limit, show whole; Copy to box still takes the whole message.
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
let MemoryRouter: (p: object) => ReactNode;
let createRoot: typeof import("react-dom/client").createRoot;
before(async () => {
  ({ createRoot } = await import("react-dom/client"));
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
  ({ MessageRow } = await vite.ssrLoadModule("/src/pages/agents/Chat.tsx"));
  ({ MemoryRouter } = await vite.ssrLoadModule("/test/withRouter.ts"));
});
after(() => vite.close());

const dev = { id: "dev", name: "Kiln Dev", avatar: { svg: "" }, role: "dev", project: "shop" };
const noop = () => {};
const LONG = Array.from({ length: 30 }, (_, i) => `line ${i + 1} of the refund log`).join("\n");
const msg = (content: string, meta: object = {}) => ({ id: 9, agent_id: "dev", role: "user", kind: "text", content, meta, created_at: "2026-12-14T09:30:00Z" });

function draw(m: object, onCopy: (m: object) => void = noop) {
  const div = document.body.appendChild(document.createElement("div"));
  const row = h(MessageRow, { m, agent: dev, agents: [dev], grill: null, onClearWith: async () => {}, onReply: noop, onCopy, onJump: noop });
  act(() => createRoot(div).render(h(MemoryRouter, null, row)));
  return div;
}

/** Draws with every element `height` tall to the cut's measure. */
function drawTall(height: number, m: object, onCopy?: (m: object) => void) {
  const was = Object.getOwnPropertyDescriptor(dom.window.HTMLElement.prototype, "scrollHeight");
  Object.defineProperty(dom.window.HTMLElement.prototype, "scrollHeight", { configurable: true, get: () => height });
  try {
    return draw(m, onCopy);
  } finally {
    if (was) Object.defineProperty(dom.window.HTMLElement.prototype, "scrollHeight", was);
    else delete (dom.window.HTMLElement.prototype as any).scrollHeight;
  }
}

const click = (el: Element) => act(() => void el.dispatchEvent(new dom.window.MouseEvent("click", { bubbles: true })));
const showAll = (div: Element) => [...div.querySelectorAll("button")].find((b) => b.textContent === "Show all");
const text = (div: Element) => div.querySelector<HTMLElement>(".whitespace-pre-wrap")!;

test("a long message shows its first lines with a fade and Show all, which opens it in place and moves focus to it", () => {
  const div = drawTall(600, msg(LONG));
  const body = text(div);
  assert.equal(body.style.maxHeight, "184px");
  assert.match(body.className, /overflow-hidden/);
  assert.match(body.className, /mask-image/, "the last lines fade");
  assert.equal(body.textContent, LONG, "the whole text is there, only clipped");
  assert.ok(body.parentElement!.className.includes("rounded-2xl"), "inside the bubble, with the bar");
  click(showAll(div)!);
  assert.equal(body.style.maxHeight, "");
  assert.doesNotMatch(body.className, /mask-image/);
  assert.equal(document.activeElement, body);
  assert.equal(showAll(div), undefined, "the bar goes");
});

test("a short message, or one only a line or two over the limit, shows whole with no Show all", () => {
  const short = draw(msg("Ship it."));
  assert.equal(showAll(short), undefined);
  assert.equal(text(short).style.maxHeight, "");
  const nearly = drawTall(230, msg(LONG));
  assert.equal(showAll(nearly), undefined);
  assert.equal(text(nearly).style.maxHeight, "");
});

test("a cancelled long message is cut the same way, keeps its cancelled style, and Copy to box takes all of it", () => {
  let copied: any = null;
  const div = drawTall(600, msg(LONG, { cancelled: true }), (m) => (copied = m));
  assert.equal(text(div).style.maxHeight, "184px");
  assert.match(text(div).className, /line-through/);
  assert.ok(showAll(div));
  click([...div.querySelectorAll("button")].find((b) => b.textContent!.includes("Copy to box"))!);
  assert.equal(copied.content, LONG);
});
