// Settings → Components (#1140), in jsdom with `api` stubbed: every Component the registry returns, in its order, with
// its live example drawn by the chat's code and its data's fields; Loft's own cards marked "placed by Loft"; loading
// and error states.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h } from "react";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/settings/components", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "MouseEvent", "KeyboardEvent", "CustomEvent", "localStorage", "matchMedia", "requestAnimationFrame", "cancelAnimationFrame"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });
Object.assign(globalThis, { EventSource: class { addEventListener() {} removeEventListener() {} close() {} }, ResizeObserver: class { observe() {} disconnect() {} }, IntersectionObserver: class { observe() {} disconnect() {} } });
globalThis.fetch = (async () => new Response(JSON.stringify({ platform: "macos", features: [] }), { status: 200 })) as typeof fetch;

let vite: ViteDevServer;
let api: any;
let createRoot: typeof import("react-dom/client").createRoot;
before(async () => {
  ({ createRoot } = await import("react-dom/client"));
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
  ({ api } = await vite.ssrLoadModule("/src/lib/api.ts"));
  for (const k of Object.keys(api)) if (typeof api[k] === "function" && k !== "info") api[k] = () => new Promise(() => {});
  api.org = async () => ({ on: false });
});
after(() => vite.close());

const flush = () => act(async () => new Promise((r) => setTimeout(r, 10)));

/** What GET /api/components returns: the registry, with a Component a later ticket might add ("tally"). */
const registry = [
  {
    name: "table", title: "Table", purpose: "Rows and columns of facts: results, comparisons, lists with numbers.", agents: true,
    example: { title: "Errors by step, last 7 days", columns: ["Page", "Sessions"], rows: [["checkout", 412], ["cart", 388]] },
    fields: [
      { name: "columns", type: "list", optional: false, description: "The column headers, left to right." },
      { name: "rows", type: "list of lists", optional: false, description: "Each row's cells, one per column." },
      { name: "title", type: "text", optional: true, description: "A line above the table." },
    ],
  },
  {
    name: "image", title: "Image", purpose: "A picture with a caption: a screenshot, a chart, a photo.", agents: true,
    example: { path: "scratch/checkout-after.png", caption: "Checkout after the fix" },
    fields: [{ name: "caption", type: "text", optional: false, description: "What it shows." }],
  },
  {
    name: "pull_requests", title: "Pull requests", purpose: "Pull requests in the order given, each with its status and Merge.", agents: true,
    example: { pull_requests: ["https://github.com/kiln/shop/pull/41", "https://github.com/kiln/shop/pull/42"] },
    fields: [{ name: "pull_requests", type: "list", optional: false, description: null }],
  },
  {
    name: "issue", title: "Issue card", purpose: "One issue with its status; a click opens it.", agents: true,
    example: { url: "https://github.com/kiln/shop/issues/128" }, fields: [{ name: "url", type: "text", optional: false, description: null }],
  },
  { name: "tally", title: "Tally", purpose: "A count.", agents: true, example: { n: 3 }, fields: [{ name: "n", type: "number", optional: false, description: null }] },
  { name: "permission", title: "Permission", purpose: "Asks you to allow a tool call, with Allow and Deny.", agents: false, example: null, fields: [] },
  { name: "end_of_planning", title: "End of planning", purpose: "The card that closes planning and starts a Delivery.", agents: false, example: null, fields: [] },
];

async function render() {
  const { MemoryRouter, Routes, Route } = await vite.ssrLoadModule("/test/withRouter.ts");
  const { default: SettingsPage } = await vite.ssrLoadModule("/src/pages/Settings.tsx");
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  await act(async () => root.render(h(MemoryRouter, { initialEntries: ["/settings/components"] }, h(Routes, null, h(Route, { path: "/settings/:page", element: h(SettingsPage) })))));
  await flush();
  return { div, unmount: () => act(() => root.unmount()) };
}
const page = (div: Element) => div.querySelector("section[aria-labelledby=settings-page]")!;

test("Components lists every Component of the registry with its example and data, then Loft's own cards", async () => {
  api.components = async () => registry;
  const { div, unmount } = await render();
  assert.equal(div.querySelector("nav[aria-label=Settings] a[aria-current=page]")!.textContent, "Components");
  assert.equal(div.querySelector("#settings-page")!.textContent, "Components");
  assert.match(page(div).textContent!, /What agents can show in their replies\. An agent places one with the show tool\./);
  const cards = [...page(div).querySelectorAll("section[id]")];
  assert.deepEqual(cards.map((c) => c.id), ["component-table", "component-image", "component-pull_requests", "component-issue", "component-tally", "placed-by-loft"], "in the registry's order; a new one needs no other change");
  const [table, image, prs, issue, tally, lofts] = cards;
  assert.equal(table.querySelector("h3")!.textContent, "Tabletable", "the name in words, then the name agents pass");
  assert.equal(table.querySelector("h3 .chip")!.textContent, "table");
  assert.match(table.textContent!, /Rows and columns of facts/);
  // The example is drawn by the chat's own table.
  const t = table.querySelector("table")!;
  assert.equal(t.querySelector("caption")!.textContent, "Errors by step, last 7 days");
  assert.equal(t.querySelectorAll("tbody tr").length, 2);
  const rows = [...table.querySelectorAll("dl > div")].map((r) => [...r.children].map((c) => c.textContent));
  assert.deepEqual(rows, [
    ["columns", "list", "The column headers, left to right."],
    ["rows", "list of lists", "Each row's cells, one per column."],
    ["title", "text, optional", "A line above the table."],
  ]);
  assert.equal(table.querySelector(".eyebrow")!.textContent, "Data");
  // The image's example is a workspace file, so the gallery draws a picture it ships, with the example's caption.
  const img = image.querySelector(".bg-ink-950 figure img") as HTMLImageElement;
  assert.match(img.src, /^data:image\/svg\+xml/);
  assert.equal(img.alt, "Checkout after the fix");
  assert.equal(image.querySelector("figcaption")!.textContent, "Checkout after the fix");
  // The example PRs and issue aren't tracked: the gallery draws them from made-up ones, which nobody can merge or open.
  const merges = [...prs.querySelectorAll("button")].filter((b) => /^Merge /.test(b.getAttribute("aria-label") ?? ""));
  assert.equal(merges.length, 2, "full rows with Merge, not plain links");
  assert.equal(merges[1].hasAttribute("disabled"), true, "the second is stacked on the first");
  assert.match(prs.textContent!, /Refund webhooks retry on a 5xx/);
  assert.ok(prs.querySelector("[inert]"), "the example can't be used");
  const card = issue.querySelector("[data-issue-card=example]")!;
  assert.match(card.textContent!, /kiln\/shop#128/);
  assert.ok(card.closest("[inert]"));
  assert.deepEqual([...tally.querySelectorAll("dl > div")].map((r) => r.textContent), ["nnumber"], "a field with no description");
  assert.equal(lofts.querySelector("h3")!.textContent, "Placed by Loft");
  assert.match(lofts.textContent!, /Loft's own tools place these\. Agents can't show them\./);
  assert.deepEqual([...lofts.querySelectorAll("li")].map((li) => [...li.querySelectorAll("p, .chip")].map((e) => e.textContent)), [
    ["Permission", "Asks you to allow a tool call, with Allow and Deny.", "placed by Loft"],
    ["End of planning", "The card that closes planning and starts a Delivery.", "placed by Loft"],
  ]);
  assert.equal(lofts.querySelector("table"), null, "no live example");
  unmount();
});

test("while loading, two skeleton panels; on an error, a line and Try again, which loads it again", async () => {
  api.components = () => new Promise(() => {});
  let { div, unmount } = await render();
  assert.equal(page(div).querySelectorAll("[aria-busy] .panel").length, 2);
  unmount();

  let calls = 0;
  api.components = async () => {
    if (++calls === 1) throw new Error("down");
    return registry;
  };
  ({ div, unmount } = await render());
  const alert = page(div).querySelector("[role=alert]")!;
  assert.equal(alert.textContent, "Couldn't load the Components.Try again");
  await act(async () => [...alert.querySelectorAll("button")].find((b) => b.textContent === "Try again")!.click());
  await flush();
  assert.equal(calls, 2);
  assert.equal(page(div).querySelector("[role=alert]"), null);
  assert.ok(page(div).querySelector("#component-table table"));
  unmount();
});
