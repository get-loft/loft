// The image Component in a chat reply (#1142): an agent placed it with `show`; Chat draws the image with its caption
// instead of printing its text version, and a click opens it in the ImageViewer.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h, type ReactNode } from "react";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "MouseEvent", "KeyboardEvent", "localStorage", "matchMedia"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });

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

const dev = { id: "dev", name: "Loft Dev", avatar: { svg: "" }, role: "dev", project: "loft" };
const noop = () => {};

/** A reply whose text ends with each Component's text version, as the backend stores it. */
function reply(text: string, components: { name: string; data: object; text: string }[]) {
  const content = [text, ...components.map((c) => c.text)].filter(Boolean).join("\n\n");
  return { id: 1, agent_id: "dev", role: "assistant", kind: "text", content, meta: { components }, created_at: "2026-12-09T14:14:00Z" };
}

function draw(m: object) {
  const div = document.body.appendChild(document.createElement("div"));
  act(() => createRoot(div).render(h(MemoryRouter, null, h(MessageRow, { m, agent: dev, agents: [dev], grill: null, onClearWith: async () => {}, onReply: noop, onCopy: noop, onJump: noop }))));
  return div;
}

const image = (data: object) => ({ name: "image", data, text: "TEXT VERSION" });
const caption = "Checkout after the fix: the Pay button stays in view";
const fire = (el: Element, type: string) => act(() => el.dispatchEvent(new dom.window.Event(type)));

test("an image is drawn under the reply's text with its caption, a skeleton until it loads", () => {
  const div = draw(reply("The Pay button no longer slides under the keyboard:", [image({ url: "https://x.dev/a.png", caption })]));
  assert.ok(!div.textContent!.includes("TEXT VERSION"), "the text version isn't printed");
  const img = div.querySelector("figure img")!;
  assert.equal(img.getAttribute("src"), "https://x.dev/a.png");
  assert.equal(img.getAttribute("alt"), caption, "the caption is its alt text");
  assert.equal(div.querySelector("figcaption")!.textContent, caption);
  assert.ok(div.querySelector(".skeleton.h-\\[200px\\].w-\\[320px\\]"), "a 320x200 skeleton while it loads");
  assert.match(img.closest("button")!.className, /hidden/);
  fire(img, "load");
  assert.equal(div.querySelector(".skeleton"), null);
  const open = img.closest("button")!;
  assert.match(open.className, /cursor-zoom-in/);
  assert.equal(open.getAttribute("aria-label"), `Open image: ${caption}`);
  assert.match(img.className, /max-h-\[320px\]/);
  assert.match(img.className, /rounded-xl/);
  assert.match(img.className, /border-line/);
});

test("a click opens it full size in the ImageViewer with its caption; Esc closes it", () => {
  const div = draw(reply("", [image({ url: "/api/agents/dev/uploads/1b4e28ba-2fa1-11d2-883f-0016d3cca427.png", caption })]));
  const img = div.querySelector("figure img")!;
  fire(img, "load");
  act(() => img.closest("button")!.dispatchEvent(new MouseEvent("click", { bubbles: true })));
  const viewer = document.body.querySelector("[role=dialog]")!;
  assert.equal(viewer.getAttribute("aria-label"), caption);
  assert.equal(viewer.querySelector("img")!.getAttribute("src"), "/api/agents/dev/uploads/1b4e28ba-2fa1-11d2-883f-0016d3cca427.png");
  act(() => (viewer as HTMLElement).dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })));
  assert.equal(document.body.querySelector("[role=dialog]"), null);
});

test("an image that can't load says so with its link, and keeps its caption", () => {
  const div = draw(reply("Here:", [image({ url: "https://x.dev/gone.png", caption })]));
  fire(div.querySelector("figure img")!, "error");
  assert.equal(div.querySelector("figure img"), null);
  assert.equal(div.querySelector(".skeleton"), null);
  assert.match(div.textContent!, /Couldn't load this image\.Open its link/);
  const link = [...div.querySelectorAll("a")].find((a) => a.textContent === "Open its link")!;
  assert.equal(link.getAttribute("href"), "https://x.dev/gone.png");
  assert.equal(link.getAttribute("target"), "_blank");
  assert.equal(div.querySelector("figcaption")!.textContent, caption);
});

test("an image the web can't draw (not https, or not Loft's upload) shows its text version", () => {
  const div = draw(reply("Here:", [{ name: "image", data: { url: "http://x.dev/a.png", caption }, text: "A: http://x.dev/a.png" }, { name: "image", data: { path: "a.png", caption }, text: "B: a.png" }]));
  assert.equal(div.querySelector("figure img"), null);
  assert.match(div.querySelector(".prose-chat")!.textContent!, /A: http:\/\/x\.dev\/a\.png\s*B: a\.png/);
});
