// The table Component in a chat reply (#1139): an agent placed it with `show`, and Chat draws it from the message's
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

const rows = (n: number) => Array.from({ length: n }, (_, i) => [`page ${i + 1}`, "Pay button", 400 - i, `${i}.5%`]);
const table = (data: object) => ({ name: "table", data, text: "TEXT VERSION" });

test("a table is drawn under the reply's text, with its title as caption and the count, not its text version", () => {
  const div = draw(reply("Here is where checkout loses people.", [table({ title: "Errors by step", columns: ["Page", "Step", "Sessions", "Error rate"], rows: rows(5) })]));
  assert.ok(!div.textContent!.includes("TEXT VERSION"), "the text version isn't printed");
  assert.match(div.querySelector(".prose-chat")!.textContent!, /Here is where checkout loses people\./);
  const t = div.querySelector("table")!;
  assert.equal(t.querySelector("caption")!.textContent, "Errors by step");
  assert.match(div.textContent!, /Errors by step5 rows/);
  const heads = [...t.querySelectorAll("th")];
  assert.deepEqual(heads.map((th) => [th.textContent, th.getAttribute("scope")]), [["Page", "col"], ["Step", "col"], ["Sessions", "col"], ["Error rate", "col"]]);
  assert.equal(t.querySelectorAll("tbody tr").length, 5);
  // Numbers are right-aligned in mono, header too; text cells aren't.
  assert.ok(heads[2].className.includes("text-right") && heads[3].className.includes("text-right"));
  assert.ok(!heads[0].className.includes("text-right"));
  const cells = [...t.querySelectorAll("tbody tr")[0].querySelectorAll("td")];
  assert.ok(cells[2].className.includes("font-mono") && cells[2].className.includes("tabular-nums"));
  assert.ok(cells[2].className.includes("text-[12px]") && !cells[2].className.includes("text-[13px]"), "numbers are {typography.mono}, 12px");
  assert.ok(!cells[1].className.includes("font-mono") && cells[1].className.includes("text-[13px]"));
  assert.match(cells[1].firstElementChild!.className, /\[overflow-wrap:anywhere\]/, "a long unbroken word wraps at 280px");
  const area = div.querySelector("[role=region]")!;
  assert.equal(area.getAttribute("tabindex"), "0", "the scrolling area takes keyboard focus");
  assert.match(area.className, /focus-visible:outline-accent/, "with the accent focus ring");
  assert.ok(!div.textContent!.includes("Show all"));
});

test("a long table shows 10 rows and Show all opens the rest in place", () => {
  const div = draw(reply("All 24 steps:", [table({ title: "Errors", columns: ["Page", "Step", "Sessions", "Error rate"], rows: rows(24) })]));
  assert.equal(div.querySelectorAll("tbody tr").length, 10);
  assert.match(div.textContent!, /Errors24 rows/, "the head counts every row");
  const more = [...div.querySelectorAll("button")].find((b) => b.textContent === "Show all 24 rows")!;
  assert.match(more.className, /focus-visible:outline-accent/);
  assert.match(more.className, /max-md:min-h-11/, "44px to tap on a phone");
  more.focus();
  act(() => more.dispatchEvent(new MouseEvent("click", { bubbles: true })));
  assert.equal(div.querySelectorAll("tbody tr").length, 24);
  assert.equal(document.activeElement, div.querySelector("[role=region]"), "focus moves to the table, not the page");
  assert.ok(![...div.querySelectorAll("button")].some((b) => b.textContent!.startsWith("Show all")), "no Show less");
});

test("without a title there is no head line; with no rows it says so; several follow in order", () => {
  const div = draw(reply("Without a title, and with nothing to list:", [
    table({ columns: ["Page"], rows: [["checkout"]] }),
    table({ title: "Failed deploys this week", columns: ["Deploy"], rows: [] }),
  ]));
  const frames = [...div.querySelectorAll(".rounded-2xl.border-line-strong")];
  assert.equal(frames.length, 2);
  assert.equal(frames[0].firstElementChild!.getAttribute("role"), "region", "the first frame starts at its column headers");
  assert.equal(frames[1].textContent, "Failed deploys this week0 rowsNo rows.");
  assert.equal(frames[1].querySelector("table"), null);
});

test("a table the web can't draw shows its text version as chat text", () => {
  const div = draw(reply("Here:", [{ name: "table", data: { columns: "Page", rows: 3 }, text: "| Page |" }, { name: "chart", data: {}, text: "A chart." }]));
  assert.equal(div.querySelector("table"), null);
  assert.match(div.querySelector(".prose-chat")!.textContent!, /Here:\s*\| Page \|\s*A chart\./);
});
