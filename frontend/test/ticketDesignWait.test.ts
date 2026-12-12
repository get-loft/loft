// A spec's ticket's own page shows the wait for the design with a Skip design that frees only that ticket (#681), in
// jsdom against a fake API.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h, type ReactNode } from "react";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "MouseEvent", "KeyboardEvent", "CustomEvent", "localStorage", "matchMedia", "getComputedStyle"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });
Object.assign(globalThis, { EventSource: class { addEventListener() {} removeEventListener() {} close() {} } });

let refuse: string | null = null;
const posted: { url: string; body: any }[] = [];
globalThis.fetch = (async (url: string, init?: RequestInit) => {
  if (init?.method === "POST") {
    posted.push({ url, body: JSON.parse(String(init.body ?? "{}")) });
    if (refuse) return new Response(JSON.stringify({ error: refuse }), { status: 400 });
    return new Response(JSON.stringify({ ok: true, message: "Skipped.", state: "running", started: true }), { status: 200 });
  }
  return new Response("[]", { status: 200 });
}) as typeof fetch;

let vite: ViteDevServer;
let SpecTicketWait: (p: object) => ReactNode;
let ticketDesignWait: (t: object, d: object[]) => { d: any; number: number } | null;
let MemoryRouter: (p: object) => ReactNode;
let createRoot: typeof import("react-dom/client").createRoot;
before(async () => {
  ({ createRoot } = await import("react-dom/client"));
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
  ({ SpecTicketWait } = await vite.ssrLoadModule("/src/pages/TaskActions.tsx"));
  ({ ticketDesignWait } = await vite.ssrLoadModule("/src/lib/specViews.ts"));
  ({ MemoryRouter } = await vite.ssrLoadModule("/test/withRouter.ts"));
});
after(() => vite.close());

const task = (id: string, n: number) => ({
  id, title: id, description: "", labels: ["ui", "needs-design"], owner: "", state: "open", kind: "work", status: "todo", priority: "normal",
  github: { repo: "octo/app", number: n, url: "", state: "open", updated_at: "" }, project: "app", agent_id: null, parent_id: "spec-970",
  depends_on: [], due_at: null, created_by: "user", note: "", summary: "", error: "", created_at: "", updated_at: "", started_at: null, completed_at: null,
});
const designer = { agent_id: "iris", agent_name: "Iris" };
const row = (n: number, state = "open") => ({ number: n, title: `t${n}`, state, skipped: "" });
const summary = (wait: object | null) => ({ repo: "octo/app", spec: 970, spec_id: "spec-970", local: false, state: "running", started: true, tickets: [row(971), row(972, "started"), row(973)], design_wait: wait });
const waiting = summary({ tickets: ["#971", "#973"], numbers: [971, 973], designer });

test("a spec's ticket waits for the design when its Delivery names it, and only then", () => {
  assert.equal(ticketDesignWait(task("t-973", 973), [waiting])?.number, 973);
  assert.equal(ticketDesignWait(task("t-972", 972), [waiting]), null, "being built: it doesn't wait");
  assert.equal(ticketDesignWait(task("t-971", 971), [summary(null)]), null);
  assert.equal(ticketDesignWait(task("t-971", 971), [summary({ tickets: ["#971"], designer })]), null, "an older server doesn't say which");
  assert.equal(ticketDesignWait({ ...task("t-971", 971), github: { repo: "octo/other", number: 971 } }, [waiting]), null, "another repo's #971");
});

async function render(t: object, deliveries: object[]) {
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  let reloads = 0;
  let now = deliveries;
  const draw = () => act(() => root.render(h(MemoryRouter as any, {}, h(SpecTicketWait as any, { task: t, deliveries: now, reload: async () => { reloads++; draw(); } }))));
  draw();
  await act(() => new Promise((r) => setTimeout(r, 50)));
  return { div, unmount: () => act(() => root.unmount()), set: (d: object[]) => (now = d), reloads: () => reloads };
}
const buttons = (el: Element) => [...el.querySelectorAll("button")].map((b) => b.textContent);

test("a spec's ticket's page says “This ticket” with UI grill and Skip design, which frees only it", async () => {
  (posted.length = 0), (refuse = null);
  const { div, unmount, set, reloads } = await render(task("t-973", 973), [waiting]);
  try {
    const line = div.querySelector("[data-design-wait]")!;
    assert.equal(line.querySelector("span")!.textContent, "This ticket waits for your design approval.");
    assert.deepEqual(buttons(line), ["UI grill", "Skip design"]);
    assert.equal(div.querySelector<HTMLButtonElement>("[data-skip-design]")!.title, "Builds it now, without mockups. The Designer still reviews it.");
    set([summary({ tickets: ["#971"], numbers: [971], designer })]);
    await act(async () => div.querySelector<HTMLButtonElement>("[data-skip-design]")!.click());
    await act(() => new Promise((r) => setTimeout(r, 50)));
    assert.deepEqual(posted, [{ url: "/api/deliveries/skip-design", body: { repo: "octo/app", spec: 970, ticket: 973 } }]);
    assert.equal(reloads(), 1);
    assert.equal(div.querySelector("[data-design-wait]"), null, "the wait goes once the page read the new state");
  } finally {
    unmount();
  }
});

test("a refused Skip design on a spec's ticket's page says why under the line", async () => {
  (posted.length = 0), (refuse = "#973 is already being built, so its design can't be skipped any more.");
  const { div, unmount } = await render(task("t-973", 973), [waiting]);
  try {
    await act(async () => div.querySelector<HTMLButtonElement>("[data-skip-design]")!.click());
    await act(() => new Promise((r) => setTimeout(r, 50)));
    assert.match(div.querySelector("[data-design-wait]")!.textContent ?? "", /#973 is already being built, so its design can't be skipped any more\.$/);
  } finally {
    refuse = null;
    unmount();
  }
});

test("a ticket that doesn't wait for the design shows nothing", async () => {
  const { div, unmount } = await render(task("t-972", 972), [waiting]);
  assert.equal(div.innerHTML, "");
  unmount();
});
