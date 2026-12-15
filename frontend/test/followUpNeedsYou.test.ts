// Follow-ups in Needs you and in a Delivery's done summary (#739), in jsdom against a fake API: a medium or high
// Follow-up's item (its Follow-up chip, severity chip, where it was found, Dismiss that asks why and Open issue, no Done),
// and the spec page's "Follow-ups it left" under the measures, highest first, or no line at all without one.
import { after, afterEach, before, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h, type ReactNode } from "react";
import { itemView, kindTag, reloadsOn, type NeedsYouItem } from "../src/lib/needsYou.ts";
import { leftOn } from "../src/lib/followUps.ts";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "MouseEvent", "KeyboardEvent", "CustomEvent", "localStorage", "matchMedia", "getComputedStyle"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });

let calls: { method: string; url: string; body: any }[] = [];
let refuse: string | null = null;
globalThis.fetch = (async (url: string, init?: RequestInit) => {
  const method = init?.method ?? "GET";
  calls.push({ method, url, body: init?.body ? JSON.parse(String(init.body)) : undefined });
  if (refuse) return new Response(JSON.stringify({ error: refuse }), { status: 409 });
  return new Response(JSON.stringify({ ok: true }), { status: 200 });
}) as typeof fetch;

let vite: ViteDevServer;
let ItemCard: (p: object) => ReactNode;
let RoundsDetail: (p: object) => ReactNode;
let MemoryRouter: (p: object) => ReactNode;
let createRoot: typeof import("react-dom/client").createRoot;
before(async () => {
  ({ createRoot } = await import("react-dom/client"));
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
  ({ ItemCard } = await vite.ssrLoadModule("/src/pages/NeedsYou.tsx"));
  ({ RoundsDetail } = await vite.ssrLoadModule("/src/pages/SpecViews.tsx"));
  ({ MemoryRouter } = await vite.ssrLoadModule("/test/withRouter.ts"));
});
after(() => { vite.close(); dom.window.close(); });
afterEach(() => { calls = []; refuse = null; document.body.innerHTML = ""; });

/** A high Follow-up's item, as `GET /api/needs-you` sends it. */
const item = (over: Partial<NeedsYouItem> = {}): NeedsYouItem => ({
  id: "follow_up:fu1", type: "follow_up", urgency: 2, agent: { id: "sec", name: "Kiln Security" }, task_id: "fu1",
  title: "Session cookie written to sync.log on every retry",
  reason: "Found on #416 of spec Offline sync. The sync worker logs the session cookie on every retry.",
  text: "", created_at: new Date(Date.now() - 40 * 60_000).toISOString(), age_seconds: 2400,
  links: [{ label: "Issue", path: "/issues/fu1" }],
  actions: [
    { kind: "dismiss_follow_up", label: "Dismiss", method: "POST", path: "/api/issues/fu1/dismiss", body: { reason: "" } },
    { kind: "open", label: "Open issue", target: { screen: "task", task_id: "fu1" } },
  ],
  project: "kiln",
  severity: "high",
  ...over,
});

function render(i: NeedsYouItem) {
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  let done = 0;
  act(() => root.render(h(MemoryRouter as any, {}, h("ul", {}, h(ItemCard as any, { item: i, fresh: true, onDone: () => done++ })))));
  return { div, done: () => done, unmount: () => act(() => root.unmount()) };
}

function detail(m: object) {
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  act(() => root.render(h(MemoryRouter as any, {}, h(RoundsDetail as any, { m }))));
  return { div, unmount: () => act(() => root.unmount()) };
}

const buttons = (el: Element | Document) => [...el.querySelectorAll("button")];
const button = (el: Element | Document, name: RegExp) => buttons(el).find((b) => name.test(b.textContent ?? ""))!;
const click = (el: Element) => act(async () => { el.dispatchEvent(new dom.window.MouseEvent("click", { bubbles: true })); await new Promise((r) => setTimeout(r, 20)); });
/** What `el` reads, its text nodes joined by spaces as a screen lays them out, no space before punctuation. */
function text(el: Element | null): string {
  if (!el) return "";
  const w = document.createTreeWalker(el, 4), parts: string[] = [];
  for (let n = w.nextNode(); n; n = w.nextNode()) parts.push(n.textContent ?? "");
  return parts.join(" ").replace(/\s+/g, " ").replace(/ ([.,:”])/g, "$1").trim();
}

test("a Follow-up's item leads with its Follow-up and severity chips, says where it was found, and offers Dismiss and Open issue, with no Done", () => {
  assert.deepEqual(kindTag("follow_up"), { label: "Follow-up", tone: "warn" });
  const v = itemView(item(), "localhost");
  assert.deepEqual(v.calls, [], "Dismiss isn't sent at once: it asks why first");
  assert.equal(v.dismissFollowUp?.path, "/api/issues/fu1/dismiss");
  assert.equal(v.dismiss, null, "no Done: it leaves when the Follow-up does");
  assert.deepEqual(v.open, [{ label: "Open issue", place: { to: "/issues/fu1" } }]);

  const { div, unmount } = render(item());
  try {
    const chip = div.querySelector(".chip")!;
    assert.equal(chip.textContent, "Follow-up");
    assert.ok(chip.className.includes("text-warn"));
    assert.ok(div.querySelector("span.rounded-full.bg-warn"), "the amber Needs you dot");
    const sev = div.querySelector("[data-severity]")!;
    assert.equal(sev.getAttribute("data-severity"), "high");
    assert.equal(sev.textContent, "High", "the word, not the colour alone");
    assert.ok(sev.className.includes("text-bad"));
    assert.equal(chip.nextElementSibling, sev, "the severity right after the Follow-up chip, before the title");
    assert.equal(div.querySelector("h2")!.textContent, "Session cookie written to sync.log on every retry");
    assert.match(div.textContent!, /Kiln Security · kiln · 40m ago/);
    assert.equal(div.querySelector("p")!.textContent, "Found on #416 of spec Offline sync. The sync worker logs the session cookie on every retry.");
    const dismiss = button(div, /Dismiss/);
    assert.ok(dismiss.className.includes("btn-ghost"));
    assert.equal(dismiss.nextElementSibling?.textContent, "Open issue", "Dismiss, then Open issue");
    assert.ok(div.querySelector("a[href='/issues/fu1']")!.className.includes("btn-ghost"));
    assert.equal(div.querySelector("[data-needs-you-done]"), null);
  } finally { unmount(); }

  // Medium in its own colour, with its word.
  const m = render(item({ severity: "medium" }));
  try {
    const sev = m.div.querySelector("[data-severity]")!;
    assert.equal(sev.textContent, "Medium");
    assert.ok(sev.className.includes("text-warn"));
  } finally { m.unmount(); }
  // Other items have no severity chip.
  const other = render(item({ id: "task:x:blocked", type: "task_blocked", severity: null, actions: [] }));
  try { assert.equal(other.div.querySelector("[data-severity]"), null); } finally { other.unmount(); }
});

test("Dismiss from the item asks why in the page's dialog, sends the reason, and the list reloads", async () => {
  const { div, done, unmount } = render(item());
  try {
    await click(button(div, /Dismiss/));
    assert.deepEqual(calls, [], "nothing sent before the dialog");
    const dlg = document.querySelector("[role=dialog]")!;
    assert.equal(text(dlg.querySelector("h3")), "Dismiss this Follow-up?");
    assert.match(text(dlg), /It closes as not planned and leaves Needs you\. You can reopen it\./);
    const why = dlg.querySelector("textarea")!;
    await act(async () => {
      Object.getOwnPropertyDescriptor(window.HTMLTextAreaElement.prototype, "value")!.set!.call(why, " Only debug builds. ");
      why.dispatchEvent(new window.Event("input", { bubbles: true }));
    });
    await click(button(dlg, /^Dismiss$/));
    assert.deepEqual(calls, [{ method: "POST", url: "/api/issues/fu1/dismiss", body: { reason: "Only debug builds." } }]);
    assert.equal(document.querySelector("[role=dialog]"), null);
    assert.equal(done(), 1, "the list reloads: the item leaves");
  } finally { unmount(); }
});

test("a refused Dismiss from the item keeps the dialog open with the server's reason", async () => {
  const { div, done, unmount } = render(item());
  try {
    await click(button(div, /Dismiss/));
    refuse = "This Follow-up is already closed (cancelled).";
    await click(button(document.querySelector("[role=dialog]")!, /^Dismiss$/));
    assert.match(text(document.querySelector("[role=dialog]")), /This Follow-up is already closed \(cancelled\)\./);
    assert.equal(done(), 0);
  } finally { unmount(); }
});

test("the list reloads when a Follow-up's item changes in place (its severity)", () => {
  assert.equal(reloadsOn(["follow_up:fu1"], ["follow_up:fu1"]), true);
  assert.equal(reloadsOn(["task:x:blocked"], ["task:x:blocked"]), false);
});

test("the spec page lists the Follow-ups the Delivery left after a rule, highest first, each linked with who found it where", () => {
  const follow_ups = [
    { id: "a", title: "Session cookie written to sync.log on every retry", severity: "high", role: "security", ticket: 416 },
    { id: "b", title: "Retry test fails when the clock crosses midnight", severity: "medium", role: "qa", ticket: 417 },
    { id: "c", title: "Old N+1 query", severity: "low", role: "code_reviewer", ticket: 0, state: "closed" },
  ];
  const { div, unmount } = detail({ by: { qa: 1, ci: 1 }, flaky: [{ at: "", head: "c1c1c1c1", job: "ios-tests", url: "u", tickets: [417] }], follow_ups });
  try {
    const box = div.querySelector("[data-follow-ups-left]")!;
    assert.ok(box.className.includes("border-t") && box.className.includes("border-line"), "a rule above it");
    assert.ok(box.compareDocumentPosition(div.querySelector("[data-flaky]")!) & dom.window.Node.DOCUMENT_POSITION_PRECEDING, "after the flaky lines");
    assert.equal(text(box.firstElementChild), "Follow-ups it left · 3");
    assert.ok(box.firstElementChild!.className.includes("text-[12.5px]") && box.firstElementChild!.className.includes("text-fg-3"));
    const rows = [...box.querySelectorAll("li")];
    assert.deepEqual(rows.map((r) => r.querySelector("[data-severity]")!.textContent), ["High", "Medium", "Low"]);
    assert.deepEqual(rows.map((r) => r.querySelector("a")!.getAttribute("href")), ["/issues/a", "/issues/b", "/issues/c"]);
    const link = rows[0].querySelector("a")!;
    assert.ok(link.className.includes("text-accent") && link.className.includes("truncate"));
    assert.deepEqual(rows.map((r) => text(r.querySelector(".font-mono:last-child"))), ["Security on #416", "QA on #417", "Code reviewer · closed"]);
    // A closed one says so: struck through, out of the accent.
    assert.deepEqual(rows.map((r) => r.hasAttribute("data-closed")), [false, false, true]);
    assert.ok(rows[2].querySelector("a")!.className.includes("line-through") && !rows[2].querySelector("a")!.className.includes("text-accent"));
    assert.ok(rows[0].lastElementChild!.className.includes("text-[10.5px]"));
  } finally { unmount(); }
});

test("a Delivery that left no Follow-up gets no new line on its spec page", () => {
  const { div, unmount } = detail({ by: { qa: 1 }, flaky: [], follow_ups: [] });
  try {
    assert.equal(div.querySelector("[data-follow-ups-left]"), null);
    assert.doesNotMatch(text(div), /Follow-up/);
  } finally { unmount(); }
  // With nothing else to show, nothing at all.
  const none = detail({ by: {}, flaky: [], follow_ups: [] });
  try { assert.equal(none.div.innerHTML, ""); } finally { none.unmount(); }
  // Only Follow-ups: the list alone.
  const only = detail({ by: {}, follow_ups: [{ id: "a", title: "T", severity: "low", role: "qa", ticket: 0, ticket_title: "Store" }] });
  try { assert.equal(text(only.div.querySelector("li")), "Low T QA on “Store”"); } finally { only.unmount(); }
});

test("who found a left Follow-up and where", () => {
  assert.equal(leftOn({ role: "designer", ticket: 418 }), "Designer on #418");
  assert.equal(leftOn({ role: "qa", ticket: 0, ticket_title: "Store" }), "QA on “Store”");
  assert.equal(leftOn({ role: "code_reviewer", ticket: 0 }), "Code reviewer");
});

test("Start delivery on a Follow-up's item (#740): first, primary with its play icon, one click that breathes, then the list reloads", async () => {
  const start = { kind: "start_follow_up", label: "Start delivery", method: "POST", path: "/api/issues/fu1/start-delivery", body: {} };
  const i = item({ actions: [start, ...item().actions] });
  const r = render(i);
  try {
    const row = r.div.querySelector("li > div > div:last-of-type")!;
    const labels = [...row.querySelectorAll("button, a")].map((b) => text(b));
    assert.deepEqual(labels, ["Start delivery", "Dismiss", "Open issue"]);
    const b = button(r.div, /Start delivery/);
    assert.match(b.className, /btn-primary/);
    assert.ok(b.querySelector("svg"), "its play icon");
    let release = () => {};
    const held = new Promise<void>((res) => (release = res));
    const real = globalThis.fetch;
    globalThis.fetch = (async (url: string, init?: RequestInit) => { await held; return real(url, init); }) as typeof fetch;
    act(() => { b.dispatchEvent(new dom.window.MouseEvent("click", { bubbles: true })); });
    const waiting = button(r.div, /Starting…/);
    assert.ok(waiting.disabled && /animate-breathe/.test(waiting.className), waiting.className);
    await act(async () => { release(); await new Promise((res) => setTimeout(res, 20)); });
    globalThis.fetch = real;
    assert.deepEqual(calls.map((c) => [c.method, c.url]), [["POST", "/api/issues/fu1/start-delivery"]], "no confirmation");
    assert.equal(r.done(), 1, "the list reloads: the item leaves");
  } finally { r.unmount(); }
});

test("Fix in this Delivery on a Follow-up's item (#741): after Start delivery, secondary, asks which spec in the dialog, then the list reloads", async () => {
  const start = { kind: "start_follow_up", label: "Start delivery", method: "POST", path: "/api/issues/fu1/start-delivery", body: {} };
  const fix = { kind: "fix_follow_up", label: "Fix in this Delivery", method: "POST", path: "/api/issues/fu1/fix-in-delivery", body: { repo: "octo/kiln", spec: 412 } };
  const choices = [{ repo: "octo/kiln", spec: 412, title: "Offline sync", pr: 413, line: "#412 · In Delivery · 3 of 5 tickets", found_it: true, reopens: false }];
  const real = globalThis.fetch;
  globalThis.fetch = (async (url: string, init?: RequestInit) =>
    /\/fix-choices$/.test(url) ? new Response(JSON.stringify({ choices }), { status: 200 }) : real(url, init)) as typeof fetch;
  const r = render(item({ actions: [start, fix, ...item().actions] }));
  try {
    const row = r.div.querySelector("li > div > div:last-of-type")!;
    assert.deepEqual([...row.querySelectorAll("button, a")].map((b) => text(b)), ["Start delivery", "Fix in this Delivery", "Dismiss", "Open issue"]);
    assert.match(button(r.div, /Fix in this Delivery/).className, /^btn\b/);
    await click(button(r.div, /Fix in this Delivery/));
    assert.deepEqual(calls.filter((c) => c.method !== "GET"), [], "it asks first");
    const d = document.querySelector("[role=dialog]")!;
    assert.match(text(d), /Fix in which Delivery\?.*Offline sync found it #412 · In Delivery · 3 of 5 tickets/);
    await click(buttons(d).find((b) => text(b) === "Fix in this Delivery")!);
    assert.deepEqual(calls.filter((c) => c.method !== "GET").map((c) => [c.method, c.url, c.body]), [["POST", "/api/issues/fu1/fix-in-delivery", { repo: "octo/kiln", spec: 412 }]]);
    assert.equal(document.querySelector("[role=dialog]"), null);
    assert.equal(r.done(), 1, "the list reloads: the item leaves");
  } finally { globalThis.fetch = real; r.unmount(); }
});

test("a refused Fix in this Delivery on a Follow-up's item (#741): the reason stays in the dialog, whose choices are read again, and the list reloads", async () => {
  const fix = { kind: "fix_follow_up", label: "Fix in this Delivery", method: "POST", path: "/api/issues/fu1/fix-in-delivery", body: { repo: "octo/kiln", spec: 412 } };
  let choices = [{ repo: "octo/kiln", spec: 412, title: "Offline sync", pr: 413, line: "#412 · In Delivery · 3 of 5 tickets", found_it: true, reopens: false }];
  const real = globalThis.fetch;
  globalThis.fetch = (async (url: string, init?: RequestInit) =>
    /\/fix-choices$/.test(url) ? new Response(JSON.stringify({ choices }), { status: 200 }) : real(url, init)) as typeof fetch;
  const r = render(item({ actions: [fix, ...item().actions] }));
  try {
    await click(button(r.div, /Fix in this Delivery/));
    const d = document.querySelector("[role=dialog]")!;
    refuse = "Spec PR #413 is merged, so spec #412 takes no more tickets. Start delivery makes this Follow-up a ticket of its own.";
    choices = [];
    await click(buttons(d).find((b) => text(b) === "Fix in this Delivery")!);
    await act(() => new Promise((res) => setTimeout(res, 10)));
    assert.ok(document.querySelector("[role=dialog]"), "the dialog stays");
    assert.match(text(d), /No spec of this project has its PR open any more\..*Spec PR #413 is merged, so spec #412 takes no more tickets\./);
    assert.equal(r.done(), 1, "the list reloads: the item no longer offers it");
  } finally { globalThis.fetch = real; r.unmount(); }
});

test("an item with no spec PR open has no Fix in this Delivery", () => {
  const view = itemView(item(), "localhost");
  assert.equal(view.fixFollowUp, null);
  const fix = { kind: "fix_follow_up", label: "Fix in this Delivery", method: "POST", path: "/api/issues/fu1/fix-in-delivery", body: {} };
  const withFix = itemView(item({ actions: [fix, ...item().actions] }), "localhost");
  assert.equal(withFix.fixFollowUp?.kind, "fix_follow_up");
  assert.ok(!withFix.calls.some((a) => a.kind === "fix_follow_up"), "not sent with one click");
});
