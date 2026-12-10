// A spec's page shows the design wait (#1124) only on a spec this Loft delivers, not on one another Owner does (#650, #1130),
// with one Skip design beside its UI grill for every ticket that waits (#681), in jsdom against a fake API.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h, type ReactNode } from "react";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "MouseEvent", "KeyboardEvent", "CustomEvent", "localStorage", "matchMedia", "getComputedStyle"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });
Object.assign(globalThis, { EventSource: class { addEventListener() {} removeEventListener() {} close() {} }, ResizeObserver: class { observe() {} unobserve() {} disconnect() {} } });

// Who owns spec #60 on GitHub, as the spec's Delivery read says.
let owner: { owner: string | null; owner_is_you: boolean } = { owner: "pedro", owner_is_you: false };
const designWait = { tickets: ["octo/loft#61"], designer: { agent_id: "des", agent_name: "Designer" } };
const posted: string[] = [];
let refuse: string | null = null;
globalThis.fetch = (async (url: string, init?: RequestInit) => {
  if (init?.method === "POST") {
    posted.push(url);
    if (refuse) return new Response(JSON.stringify({ error: refuse }), { status: 400 });
    return new Response(JSON.stringify({ ok: true, message: "Skipped.", state: "planned", started: false }), { status: 200 });
  }
  const body = url.endsWith("/issues/spec-6/delivery") ? { state: "planned", started: false, ...owner, github_tickets: [], design_wait: designWait } : [];
  return new Response(JSON.stringify(body), { status: 200 });
}) as typeof fetch;

let vite: ViteDevServer;
let SpecPanel: (p: object) => ReactNode;
let MemoryRouter: (p: object) => ReactNode;
let createRoot: typeof import("react-dom/client").createRoot;
before(async () => {
  ({ createRoot } = await import("react-dom/client"));
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
  ({ SpecPanel } = await vite.ssrLoadModule("/src/pages/SpecViews.tsx"));
  ({ MemoryRouter } = await vite.ssrLoadModule("/test/withRouter.ts"));
});
after(() => vite.close());

const spec = {
  id: "spec-6", title: "Empty states", description: "", labels: ["spec"], owner: "", state: "open", kind: "work", status: "todo", priority: "normal",
  github: { repo: "octo/loft", number: 60, url: "", state: "open", updated_at: "", sub_total: 1 }, project: "loft", agent_id: null, parent_id: null,
  depends_on: [], due_at: null, created_by: "user", note: "", summary: "", error: "", created_at: "", updated_at: "", started_at: null, completed_at: null,
};
const summary = {
  repo: "octo/loft", spec: 60, spec_id: "spec-6", local: false, state: "planned", started: false, design_wait: designWait,
  tickets: [{ number: 61, title: "Empty state", state: "open", skipped: "" }],
};
const settle = () => act(() => new Promise((r) => setTimeout(r, 150)));
async function render(s: object = summary) {
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  const props = (deliveries: object[]) => ({ spec, tasks: [], deliveries, agentById: new Map(), openTicket: () => {}, reload: () => reloads.push(rerender) });
  // The page's reload reads the summaries again: here, the Delivery as the fake now has it.
  const reloads: (() => void)[] = [];
  let now: object = s;
  const rerender = () => act(() => root.render(h(MemoryRouter as any, {}, h(SpecPanel as any, props([now])))));
  rerender();
  await settle();
  return { div, unmount: () => act(() => root.unmount()), reloads, set: (x: object) => (now = x) };
}
const button = (el: Element, text: string) => [...el.querySelectorAll("button")].some((b) => b.textContent === text);

test("a spec another Owner delivers shows no design wait nor UI grill on its page, as it shows no Start delivery", async () => {
  owner = { owner: "pedro", owner_is_you: false };
  const { div, unmount } = await render();
  try {
    assert.ok(div.querySelector('[data-spec-owner="other"]'), div.textContent!);
    assert.ok(!div.querySelector("[data-design-wait]"), div.textContent!);
    assert.ok(!button(div, "UI grill") && !button(div, "Start delivery"), div.textContent!);
  } finally {
    unmount();
  }
});

test("once it's yours (Take over, or no other Owner), the page shows the design wait and its UI grill", async () => {
  owner = { owner: "octo-me", owner_is_you: true };
  const { div, unmount } = await render();
  try {
    assert.ok(div.querySelector("[data-design-wait]"), div.textContent!);
    assert.ok(button(div, "UI grill") && button(div, "Start delivery"), div.textContent!);
  } finally {
    unmount();
  }
});

test("a spec's page has one Skip design beside UI grill, which skips every ticket that waits; the wait goes once read again", async () => {
  owner = { owner: "octo-me", owner_is_you: true };
  (posted.length = 0), (refuse = null);
  const waiting = { ...summary, design_wait: { ...designWait, tickets: ["octo/loft#61", "octo/loft#63"] }, tickets: [...summary.tickets, { number: 62, title: "Store", state: "open", skipped: "" }, { number: 63, title: "List", state: "open", skipped: "" }] };
  const { div, unmount, reloads, set } = await render(waiting);
  try {
    const line = div.querySelector("[data-design-wait]")!;
    assert.deepEqual([...line.querySelectorAll("button")].map((b) => b.textContent), ["UI grill", "Skip design"]);
    assert.equal(div.querySelectorAll("[data-skip-design]").length, 1, "no Skip design per ticket row");
    assert.equal(div.querySelector<HTMLButtonElement>("[data-skip-design]")!.title, "Builds them now, without mockups. The Designer still reviews them.");
    set({ ...waiting, design_wait: null });
    await act(async () => div.querySelector<HTMLButtonElement>("[data-skip-design]")!.click());
    await settle();
    assert.deepEqual(posted, ["/api/issues/spec-6/skip-design"]);
    reloads.forEach((r) => r());
    await settle();
    assert.equal(div.querySelector("[data-design-wait]"), null, div.textContent!);
  } finally {
    unmount();
  }
});

test("a refused Skip design on a spec's page says why under the wait", async () => {
  owner = { owner: "octo-me", owner_is_you: true };
  (posted.length = 0), (refuse = "No ticket of spec #60 waits for the design, so there's nothing to skip.");
  const { div, unmount } = await render();
  try {
    await act(async () => div.querySelector<HTMLButtonElement>("[data-skip-design]")!.click());
    await settle();
    assert.match(div.querySelector("[data-design-wait]")!.textContent ?? "", /No ticket of spec #60 waits for the design, so there's nothing to skip\.$/);
  } finally {
    refuse = null;
    unmount();
  }
});

test("started and held only by the design, the page says so in warn with the wait's buttons under it, said once (#682)", async () => {
  owner = { owner: "octo-me", owner_is_you: true };
  const held = { ...summary, state: "running", started: true, can_pause: true, state_line: { tone: "needs_you", text: "Needs you: #61 waits for your design approval" }, design_wait: { ...designWait, tickets: ["#61"], numbers: [61], holds: true } };
  const { div, unmount } = await render(held);
  try {
    assert.equal(div.querySelector("[data-delivery-badge]")!.textContent, "Needs you");
    const reason = [...div.querySelectorAll(".text-warn")].find((e) => e.textContent === "#61 waits for your design approval");
    assert.ok(reason, div.textContent!);
    const wait = div.querySelector("[data-design-wait]")!;
    assert.equal(wait.getAttribute("data-design-wait"), "buttons");
    assert.deepEqual([...wait.querySelectorAll("button")].map((b) => b.textContent), ["UI grill", "Skip design"]);
    assert.ok(reason!.compareDocumentPosition(wait) & Node.DOCUMENT_POSITION_FOLLOWING, "the buttons go under the reason");
  } finally {
    unmount();
  }
});
