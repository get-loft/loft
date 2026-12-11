// The Needs you item of a Delivery waiting for the design (#683), in jsdom against a fake API: its Design chip, UI grill
// (primary), Skip design (secondary) and Open issue (ghost), no Done, their pending labels, and the Designer busy in
// another grill.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h, type ReactNode } from "react";
import { callLook, itemView, kindTag, reloadsOn, type NeedsYouItem } from "../src/lib/needsYou.ts";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "MouseEvent", "KeyboardEvent", "CustomEvent", "localStorage", "matchMedia"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });

// Each call waits for `release`, so the pending state can be read; `answer` is what it gets back.
let calls: { url: string; body: unknown }[] = [];
let answer: object = { ok: true };
let release: () => void = () => {};
globalThis.fetch = (async (url: string, init?: RequestInit) => {
  calls.push({ url, body: init?.body ? JSON.parse(String(init.body)) : null });
  await new Promise<void>((r) => (release = r));
  return new Response(JSON.stringify(answer), { status: 200 });
}) as typeof fetch;

let vite: ViteDevServer;
let ItemCard: (p: object) => ReactNode;
let MemoryRouter: (p: object) => ReactNode;
let createRoot: typeof import("react-dom/client").createRoot;
before(async () => {
  ({ createRoot } = await import("react-dom/client"));
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
  ({ ItemCard } = await vite.ssrLoadModule("/src/pages/NeedsYou.tsx"));
  ({ MemoryRouter } = await vite.ssrLoadModule("/test/withRouter.ts"));
});
after(() => { vite.close(); dom.window.close(); });

const design = (over: Partial<NeedsYouItem> = {}): NeedsYouItem => ({
  id: "design:acme/orderdesk:970:971", type: "delivery_design", urgency: 2, agent: { id: "kiln", name: "Kiln Designer" }, task_id: "t971",
  title: "Waits for your design: Add a due date to the order form",
  reason: "#971 waits for your design approval. Its Delivery builds it once you approve the mockups in a UI grill, or skip the design.",
  text: "", created_at: new Date(Date.now() - 4 * 60_000).toISOString(), age_seconds: 240,
  links: [{ label: "Issue", path: "/issues/t971" }],
  actions: [
    { kind: "ui_grill", label: "UI grill", method: "POST", path: "/api/agents/kiln/ui-grill", body: { topic: "#970" } },
    { kind: "skip", label: "Skip design", method: "POST", path: "/api/deliveries/skip-design", body: { repo: "acme/orderdesk", spec: 970, ticket: 971 } },
    { kind: "open", label: "Open issue", target: { screen: "task", task_id: "t971" } },
  ],
  project: "orderdesk",
  ...over,
});

function render(item: NeedsYouItem) {
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  let done = 0;
  act(() => root.render(h(MemoryRouter as any, {}, h("ul", {}, h(ItemCard as any, { item, fresh: true, onDone: () => done++ })))));
  const button = (kind: string) => div.querySelector<HTMLButtonElement>(`[data-needs-you-call="${kind}"]`);
  return { div, button, done: () => done, unmount: () => act(() => root.unmount()) };
}

const click = (b: Element) => act(() => b.dispatchEvent(new dom.window.MouseEvent("click", { bubbles: true })));
const settle = () => act(async () => { release(); await new Promise((r) => setTimeout(r, 20)); });

test("the item's chip says Design in amber and its buttons go UI grill, Skip design, Open issue, with no Done", () => {
  assert.deepEqual(kindTag("delivery_design"), { label: "Design", tone: "warn" });
  const v = itemView(design(), "localhost");
  assert.deepEqual(v.calls.map((a) => a.kind), ["ui_grill", "skip"]);
  assert.deepEqual(v.open, [{ label: "Open issue", place: { to: "/issues/t971" } }], "the issue link goes where Open issue goes: once");
  assert.equal(v.dismiss, null, "it leaves on its own");
  assert.deepEqual([callLook({ kind: "ui_grill" }).variant, callLook({ kind: "skip" }).variant, callLook({ kind: "team_setup" }).variant], ["primary", "secondary", "primary"]);

  const { div, button, unmount } = render(design());
  try {
    const chip = div.querySelector(".chip")!;
    assert.equal(chip.textContent, "Design");
    assert.ok(chip.className.includes("text-warn"));
    assert.ok(div.querySelector("span.rounded-full.bg-warn"), "an amber urgency dot");
    assert.equal(div.querySelector("h2")!.textContent, "Waits for your design: Add a due date to the order form");
    assert.match(div.textContent!, /Kiln Designer · orderdesk · 4m ago/);
    assert.ok(button("ui_grill")!.className.includes("btn-primary"));
    assert.ok(button("ui_grill")!.querySelector("svg"), "UI grill has its Palette icon");
    assert.equal(button("skip")!.className.split(" ")[0], "btn", "Skip design is secondary");
    assert.ok(div.querySelector('a.btn-ghost[href="/issues/t971"]'), "Open issue is a ghost link");
    assert.equal(div.querySelector("[data-needs-you-done]"), null, "no Done");
    const order = [...div.querySelectorAll("button, a")].map((e) => e.textContent);
    assert.deepEqual(order, ["UI grill", "Skip design", "Open issue"]);
  } finally {
    unmount();
  }
});

test("UI grill shows Starting… and Skip design breathes with Skipping… until the server answers, then the list reloads", async () => {
  calls = [];
  answer = { ok: true, agent_id: "kiln" };
  const { div, button, done, unmount } = render(design());
  try {
    click(button("ui_grill")!);
    assert.equal(button("ui_grill")!.textContent, "Starting…");
    assert.ok(button("skip")!.disabled, "one at a time");
    await settle();
    assert.deepEqual(calls[0], { url: "/api/agents/kiln/ui-grill", body: { topic: "#970" } });
    assert.equal(done(), 1);
    assert.doesNotMatch(div.textContent!, /sent\./, "the item changes in place: no sent line");

    click(button("skip")!);
    assert.equal(button("skip")!.textContent, "Skipping…");
    assert.ok(button("skip")!.className.includes("animate-breathe"));
    await settle();
    assert.deepEqual(calls[1], { url: "/api/deliveries/skip-design", body: { repo: "acme/orderdesk", spec: 970, ticket: 971 } });
    assert.equal(done(), 2);
  } finally {
    unmount();
  }
});

test("a Designer in another grill says so under the buttons, and nothing reloads", async () => {
  answer = { ok: false, busy: true, agent_id: "kiln" };
  const { div, button, done, unmount } = render(design());
  try {
    click(button("ui_grill")!);
    await settle();
    assert.match(div.textContent!, /Kiln Designer is in another grill: press UI grill again once it ends\./);
    assert.equal(done(), 0);
  } finally {
    unmount();
  }
});

test("with no Designer, Ask for a Designer takes UI grill's place as the primary button", () => {
  const item = design({
    agent: null,
    actions: [
      { kind: "team_setup", label: "Ask loft for a Designer", method: "POST", path: "/api/agents/loft/messages", body: { text: "Set up a Designer…" } },
      ...design().actions.slice(1),
    ],
  });
  const { button, unmount } = render(item);
  try {
    assert.equal(button("ui_grill"), null);
    assert.equal(button("team_setup")!.textContent, "Ask loft for a Designer");
    assert.ok(button("team_setup")!.className.includes("btn-primary"));
  } finally {
    unmount();
  }
});

test("a design wait changes in place with the same id, so the page reloads on every Needs you event while one shows", () => {
  const ids = ["design:acme/orderdesk:970:971", "question:a1"];
  assert.ok(reloadsOn(ids, ids), "same ids: it still reloads, its UI grill may have started");
  assert.ok(!reloadsOn(["question:a1"], ["question:a1"]), "other items go by their ids");
});
