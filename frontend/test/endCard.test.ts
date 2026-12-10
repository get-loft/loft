// The end-of-planning card's wait for the design (#680): a standalone ticket says "This ticket" and skips its own
// design; a spec's card has its UI grill on the wait's line, beside one Skip design for all its tickets that wait (#681),
// in jsdom against a fake API.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h, type ReactNode } from "react";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "MouseEvent", "KeyboardEvent", "CustomEvent", "localStorage", "matchMedia"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });
Object.assign(globalThis, { EventSource: class { addEventListener() {} removeEventListener() {} close() {} } });

const designer = { agent_id: "iris", agent_name: "Iris" };
const alone = { repo: "octo/app", spec: 971, standalone: true, started: false, state: "planned" };
const spec = { repo: "octo/app", spec: 970, started: false, state: "planned" };
let skipped = false;
let specSkipped = false;
let refuse: string | null = null;
const posted: { url: string; body: any }[] = [];
globalThis.fetch = (async (url: string, init?: RequestInit) => {
  if (init?.method === "POST") {
    posted.push({ url, body: JSON.parse(String(init.body ?? "{}")) });
    if (refuse) return new Response(JSON.stringify({ error: refuse }), { status: 400 });
    const body = JSON.parse(String(init.body ?? "{}"));
    if (body.spec === 970) specSkipped = true;
    else skipped = true;
    return new Response(JSON.stringify({ ok: true, message: "Skipped.", ...(body.spec === 970 ? spec : alone) }), { status: 200 });
  }
  const body = url.endsWith("/deliveries/summary")
    ? [skipped ? alone : { ...alone, design_wait: { tickets: ["#971"], designer } }, specSkipped ? spec : { ...spec, design_wait: { tickets: ["#971", "#973"], designer: null } }]
    : [];
  return new Response(JSON.stringify(body), { status: 200 });
}) as typeof fetch;

let vite: ViteDevServer;
let EndCard: (p: object) => ReactNode;
let reload: () => Promise<void>;
let MemoryRouter: (p: object) => ReactNode;
let createRoot: typeof import("react-dom/client").createRoot;
before(async () => {
  ({ createRoot } = await import("react-dom/client"));
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
  ({ EndCard } = await vite.ssrLoadModule("/src/pages/agents/EndCard.tsx"));
  ({ reloadDeliverySummaries: reload } = await vite.ssrLoadModule("/src/hooks/useDeliverySummaries.ts"));
  ({ MemoryRouter } = await vite.ssrLoadModule("/test/withRouter.ts"));
});
after(() => vite.close());

const issue = (n: number, title: string) => ({ number: n, title, url: `https://github.com/octo/app/issues/${n}`, ui: true });
const card = (o: object) => ({ repo: "octo/app", spec: null, tickets: [], next_message: "", missing_roles: [], setup: null, ...o });
const settle = () => act(() => new Promise((r) => setTimeout(r, 120)));
async function render(c: object) {
  await reload();
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  act(() => root.render(h(MemoryRouter as any, {}, h(EndCard as any, { agentId: "lead", messageId: 1, card: c, onClear: async () => {} }))));
  await settle();
  return { div, unmount: () => act(() => root.unmount()) };
}
const buttons = (el: Element) => [...el.querySelectorAll("button")].map((b) => b.textContent);
const skipButton = (div: Element) => div.querySelector<HTMLButtonElement>("[data-skip-design]");

test("a standalone ticket's card says “This ticket” before Start, and Skip design takes the wait away", async () => {
  (skipped = false), (refuse = null), (posted.length = 0);
  const { div, unmount } = await render(card({ tickets: [issue(971, "Date field")], delivery: { repo: "octo/app", spec: 971, standalone: true } }));
  const line = div.querySelector("[data-design-wait]")!;
  assert.equal(line.querySelector("span")!.textContent, "This ticket waits for your design approval.");
  assert.deepEqual(buttons(line), ["UI grill", "Skip design"]);
  await act(async () => skipButton(div)!.click());
  await settle();
  assert.deepEqual(posted, [{ url: "/api/deliveries/skip-design", body: { repo: "octo/app", spec: 971 } }]);
  assert.equal(div.querySelector("[data-design-wait]"), null, "the wait goes once the card read the new state");
  assert.ok(buttons(div).includes("Start delivery"));
  unmount();
});

test("a refused Skip design on the card says why under the wait", async () => {
  (skipped = false), (refuse = "#971 is already being built, so its design can't be skipped any more."), (posted.length = 0);
  const { div, unmount } = await render(card({ tickets: [issue(971, "Date field")], delivery: { repo: "octo/app", spec: 971, standalone: true } }));
  await act(async () => skipButton(div)!.click());
  await settle();
  assert.match(div.querySelector("[data-design-wait]")!.textContent ?? "", /#971 is already being built, so its design can't be skipped any more\.$/);
  unmount();
});

test("a spec's card counts the tickets that wait, with its UI grill and one Skip design on their line, Start under them", async () => {
  (skipped = false), (specSkipped = false), (refuse = null), (posted.length = 0);
  const ui_grill = { ...designer, message: "/grill-ui #970" };
  const { div, unmount } = await render(card({ spec: issue(970, "Date field on the order form"), tickets: [issue(971, "Due date"), issue(973, "Order list")], delivery: { repo: "octo/app", spec: 970 }, ui_grill }));
  const line = div.querySelector("[data-design-wait]")!;
  assert.equal(line.querySelector("span")!.textContent, "2 tickets wait for your design approval.");
  assert.deepEqual(buttons(line), ["UI grill", "Skip design"], "the card's UI grill sits on the wait's line, Skip design beside it");
  assert.equal(buttons(div).filter((b) => b === "UI grill").length, 1, "only once on the card");
  assert.ok(!buttons(line).includes("Start delivery") && buttons(div).includes("Start delivery"), "Start delivery goes under the line");
  // One Skip design names no ticket: it skips every ticket of the spec that waits.
  await act(async () => skipButton(div)!.click());
  await settle();
  assert.deepEqual(posted, [{ url: "/api/deliveries/skip-design", body: { repo: "octo/app", spec: 970 } }]);
  assert.equal(div.querySelector("[data-design-wait]"), null, "the wait goes once the card read the new state");
  assert.ok(buttons(div).includes("Start delivery"));
  unmount();
});

test("a spec's Skip design breathes “Skipping…” until the server answers, and a refusal says why under the wait", async () => {
  (skipped = false), (specSkipped = false), (posted.length = 0);
  refuse = "No ticket of spec #970 waits for the design, so there's nothing to skip.";
  const { div, unmount } = await render(card({ spec: issue(970, "Date field on the order form"), tickets: [issue(971, "Due date"), issue(973, "Order list")], delivery: { repo: "octo/app", spec: 970 } }));
  let answer!: () => void;
  const held = new Promise<void>((r) => (answer = r));
  const real = globalThis.fetch;
  globalThis.fetch = (async (url: string, init?: RequestInit) => {
    if (init?.method === "POST") await held;
    return real(url, init);
  }) as typeof fetch;
  try {
    await act(async () => skipButton(div)!.click());
    assert.equal(skipButton(div)!.textContent, "Skipping…");
    assert.ok(skipButton(div)!.className.includes("animate-breathe"), skipButton(div)!.className);
    answer();
    await settle();
    assert.match(div.querySelector("[data-design-wait]")!.textContent ?? "", /No ticket of spec #970 waits for the design, so there's nothing to skip\.$/);
  } finally {
    globalThis.fetch = real;
    refuse = null;
    unmount();
  }
});
