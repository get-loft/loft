// The checklist Component in a chat reply (#1141): an agent placed it with `show`, and Chat draws it from the message's
// meta instead of printing its text version.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h, type ReactNode } from "react";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "MouseEvent", "localStorage", "matchMedia"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });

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

const checklist = (data: object, text = "TEXT VERSION") => ({ name: "checklist", data, text });
const refund = {
  title: "Refund work",
  items: [
    { text: "Webhook retries on a 5xx", done: true },
    { text: "Refund amount is checked against the order", done: true },
    { text: "Tests for partial refunds", done: true },
    { text: "Email the customer when a refund lands", done: false },
    { text: "Docs: the refund states", done: false },
  ],
};

test("a checklist is drawn under the reply's text: title, count, a meter to the share done and the items with their state", () => {
  const div = draw(reply("Three of the five refund tasks are done.", [checklist(refund)]));
  assert.ok(!div.textContent!.includes("TEXT VERSION"), "the text version isn't printed");
  const frame = div.querySelector(".rounded-2xl.border-line-strong")!;
  assert.match(frame.textContent!, /^Refund work3 of 5 done/);
  const meter = frame.querySelector("[style]") as HTMLElement;
  assert.equal(meter.style.width, "60%");
  assert.match(meter.className, /bg-accent/);
  assert.equal(meter.closest("[aria-hidden]")!.getAttribute("aria-hidden"), "true", "the meter is decorative");
  const list = frame.querySelector("ul")!;
  assert.equal(list.getAttribute("aria-label"), "Refund work");
  const items = [...list.querySelectorAll("li")];
  assert.deepEqual(items.map((li) => li.textContent), [
    "Done: Webhook retries on a 5xx",
    "Done: Refund amount is checked against the order",
    "Done: Tests for partial refunds",
    "Not done: Email the customer when a refund lands",
    "Not done: Docs: the refund states",
  ]);
  assert.ok(items.every((li) => li.querySelector(".sr-only")), "the state words are for screen readers only");
  // Done: a green check, muted text. Not done: an empty circle, full text. No strikethrough.
  assert.match(items[0].querySelector("svg")!.getAttribute("class")!, /lucide-circle-check.*text-good/);
  assert.match(items[0].querySelector("span")!.className, /text-fg-2/);
  assert.match(items[3].querySelector("svg")!.getAttribute("class")!, /lucide-circle\b.*text-fg-3/);
  assert.equal(items[3].querySelector("span")!.className, "text-fg");
  assert.ok(!frame.innerHTML.includes("line-through"));
  assert.equal(frame.querySelectorAll("button, input, a").length, 0, "it shows state only: no controls");
});

test("without a title the head line keeps the icon and the count; all done fills the meter", () => {
  const div = draw(reply("Without a title:", [checklist({ items: [{ text: "Lint passes", done: true }, { text: "Tests pass", done: true }] })]));
  const frame = div.querySelector(".rounded-2xl.border-line-strong")!;
  const head = frame.firstElementChild!.firstElementChild!;
  assert.ok(head.querySelector("svg.lucide-list-checks"));
  assert.equal(head.textContent, "2 of 2 done");
  assert.equal((frame.querySelector("[style]") as HTMLElement).style.width, "100%");
  assert.equal(frame.querySelector("ul")!.getAttribute("aria-label"), "Checklist");
});

test("a checklist the web can't draw shows its text version as chat text", () => {
  const div = draw(reply("Here:", [checklist({ items: [] }, "0 of 0 done"), checklist({ items: [{ text: "x", done: "yes" }] }, "- [ ] x")]));
  assert.equal(div.querySelector("ul.py-1\\.5"), null);
  assert.match(div.querySelector(".prose-chat")!.textContent!, /Here:\s*0 of 0 done\s*x/);
});
