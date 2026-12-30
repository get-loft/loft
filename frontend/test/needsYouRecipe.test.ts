// The Needs you item of a change to the CI recipe (#710), in jsdom against a fake API: its Loft CI chip, the diff whole
// in a code-block, Approve (primary), Refuse (secondary) and Open pull request (ghost), no Done, the pending button breathing
// until the server answers, and the server's refusal on the card's error line.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h, type ReactNode } from "react";
import { callLook, itemView, kindTag, type NeedsYouItem } from "../src/lib/needsYou.ts";
import { highlight } from "../src/lib/syntax.ts";
import { api } from "../src/lib/api.ts";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "MouseEvent", "KeyboardEvent", "CustomEvent", "localStorage", "matchMedia"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });

// Each call waits for `release`, so the pending state can be read; `answer` and `status` are what it gets back.
let calls: { url: string; body: unknown }[] = [];
let answer: object = { ok: true };
let status = 200;
let release: () => void = () => {};
globalThis.fetch = (async (url: string, init?: RequestInit) => {
  calls.push({ url, body: init?.body ? JSON.parse(String(init.body)) : null });
  await new Promise<void>((r) => (release = r));
  return new Response(JSON.stringify(answer), { status, headers: { "content-type": "application/json" } });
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

// Longer than the 24 lines a code-block shows before Show all: the diff still shows whole.
const context = Array.from({ length: 30 }, (_, i) => ` # line ${i}`).join("\n");
const DIFF = `${context}\n [[check]]\n name = "test"\n-run = "pnpm test"\n+run = "pnpm test --exclude e2e"\n timeout = "20m"`;
const body = (approve: boolean) => ({ repo: "acme/kiln", spec: 412, version: "ab12", approve });
const recipe = (over: Partial<NeedsYouItem> = {}): NeedsYouItem => ({
  id: "ci_recipe:acme/kiln:412:ab12", type: "ci_recipe", urgency: 2, agent: null, task_id: "t412",
  title: "Approve the CI recipe change: spec #412 Offline sync",
  reason: "The spec branch changes the CI recipe. Until you approve it, CI runs keep using the version on main.",
  text: "", created_at: new Date(Date.now() - 4 * 60_000).toISOString(), age_seconds: 240,
  links: [],
  actions: [
    { kind: "approve_recipe", label: "Approve", method: "POST", path: "/api/deliveries/ci-recipe", body: body(true) },
    { kind: "refuse_recipe", label: "Refuse", method: "POST", path: "/api/deliveries/ci-recipe", body: body(false) },
    { kind: "open", label: "Open pull request", target: { url: "https://github.com/acme/kiln/pull/413" } },
  ],
  project: "kiln",
  diff: { file: "loft-ci.toml", text: DIFF },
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

test("the item has the Loft CI chip in amber, its reason, the whole diff, and Approve, Refuse, Open pull request with no Done", () => {
  assert.deepEqual(kindTag("ci_recipe"), { label: "Loft CI", tone: "warn" });
  const v = itemView(recipe(), "localhost");
  assert.deepEqual(v.calls.map((a) => a.kind), ["approve_recipe", "refuse_recipe"]);
  assert.deepEqual(v.open, [{ label: "Open pull request", place: { href: "https://github.com/acme/kiln/pull/413" } }]);
  assert.equal(v.dismiss, null, "only a decision takes it out");
  assert.deepEqual([callLook({ kind: "approve_recipe" }).variant, callLook({ kind: "refuse_recipe" }).variant], ["primary", "secondary"]);

  const { div, button, unmount } = render(recipe());
  try {
    const chip = div.querySelector(".chip")!;
    assert.equal(chip.textContent, "Loft CI");
    assert.ok(chip.className.includes("text-warn"));
    assert.ok(div.querySelector("span.rounded-full.bg-warn"), "an amber urgency dot");
    assert.equal(div.querySelector("h2")!.textContent, "Approve the CI recipe change: spec #412 Offline sync");
    assert.match(div.textContent!, /kiln · 4m ago/);
    assert.match(div.textContent!, /Until you approve it, CI runs keep using the version on main\./);
    const block = div.querySelector(".code-block")!;
    assert.match(block.textContent!, /loft-ci\.toml\s*diff/, "the head names the file and the diff");
    assert.ok(block.querySelector('[aria-label="Copy code"]'), "with Copy");
    assert.equal(block.querySelector("pre")!.textContent, DIFF, "the diff whole, past the 24 lines a code-block cuts");
    assert.doesNotMatch(block.textContent!, /Show all/);
    const pre = block.querySelector("pre")!;
    assert.ok(pre.className.includes("whitespace-pre-wrap") && pre.className.includes("[overflow-wrap:anywhere]"), "its lines wrap: a line's end never hides past the frame");
    assert.ok(!pre.className.includes("overflow-x-auto"), pre.className);
    assert.ok(button("approve_recipe")!.className.includes("btn-primary"));
    assert.equal(button("refuse_recipe")!.className.split(" ")[0], "btn", "Refuse is secondary");
    assert.ok(div.querySelector('a.btn-ghost[href="https://github.com/acme/kiln/pull/413"]'), "Open pull request is a ghost link out");
    assert.equal(div.querySelector("[data-needs-you-done]"), null, "no Done");
    const order = [...div.querySelectorAll("li > div > div:last-of-type button, li > div > div:last-of-type a")].map((e) => e.textContent!.trim());
    assert.deepEqual(order, ["Approve", "Refuse", "Open pull request"]);
  } finally {
    unmount();
  }
});

test("the list says this page shows the diff, so the server offers Approve, and the branches", async () => {
  calls = [];
  (answer = { version: 1, count: 0, urgent: 0, new: 0, new_urgent: 0, generated_at: "", items: [] }), (status = 200);
  const list = api.needsYouList();
  release();
  await list;
  assert.equal(calls[0].url, "/api/needs-you?shows=recipe_diff,branches");
});

test("a change the server can't show whole has no Approve, says why, and keeps Refuse", () => {
  const reason = "The spec branch changes the CI recipe. CI runs keep using the version on main.\nYou can't approve it: a line the branch adds has a run of 4 or more spaces or tabs. Refuse it instead.";
  const { div, button, unmount } = render(recipe({ reason, actions: recipe().actions.slice(1) }));
  try {
    assert.equal(button("approve_recipe"), null);
    assert.ok(button("refuse_recipe"));
    assert.match(div.textContent!, /You can't approve it: a line the branch adds has a run of 4 or more spaces/);
    assert.ok(div.querySelector(".code-block"), "the diff still shows");
  } finally {
    unmount();
  }
});

test("a removed line is coloured as a keyword and an added one as a string; the lines around them stay plain", () => {
  const t = highlight(" name = \"test\"\n-run = \"pnpm test\"\n+run = \"pnpm test --exclude e2e\"\n timeout = \"20m\"", "diff")!;
  assert.deepEqual(t.map((p) => p.kind), [null, "keyword", "string", null]);
  assert.equal(t.map((p) => p.text).join(""), " name = \"test\"\n-run = \"pnpm test\"\n+run = \"pnpm test --exclude e2e\"\n timeout = \"20m\"", "nothing is lost");
});

test("Approve breathes with Approving… until the server answers, sends the version, and the item leaves with no sent line", async () => {
  calls = [];
  (answer = { ok: true, message: "You approved the CI recipe change." }), (status = 200);
  const { div, button, done, unmount } = render(recipe());
  try {
    click(button("approve_recipe")!);
    assert.equal(button("approve_recipe")!.textContent, "Approving…");
    assert.ok(button("approve_recipe")!.className.includes("animate-breathe"));
    assert.ok(button("refuse_recipe")!.disabled, "one at a time");
    await settle();
    assert.deepEqual(calls[0], { url: "/api/deliveries/ci-recipe", body: body(true) });
    assert.equal(done(), 1, "the list reloads: the item leaves");
    assert.doesNotMatch(div.textContent!, /sent\./, "no toast of its own");
  } finally {
    unmount();
  }
});

test("Refuse breathes with Refusing…, and a refusal from the server shows on the card's error line", async () => {
  calls = [];
  (answer = { error: "This change to loft-ci.toml was already approved." }), (status = 400);
  const { div, button, done, unmount } = render(recipe());
  try {
    click(button("refuse_recipe")!);
    assert.equal(button("refuse_recipe")!.textContent, "Refusing…");
    assert.ok(button("refuse_recipe")!.className.includes("animate-breathe"));
    await settle();
    assert.deepEqual(calls[0], { url: "/api/deliveries/ci-recipe", body: body(false) });
    assert.match(div.textContent!, /This change to loft-ci\.toml was already approved\./);
    assert.equal(done(), 0, "nothing reloads");
  } finally {
    unmount();
    status = 200;
  }
});
