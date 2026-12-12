// A message from another agent as a card (#1210): who sent it to whom, its kind mark, the ticket it is about,
// its text as Markdown, cut when long, and the queue actions as before. The same card in the sender's chat.
import { after, before, beforeEach, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h, type ReactNode } from "react";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "MouseEvent", "localStorage", "matchMedia", "getComputedStyle"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });
Object.assign(globalThis, { EventSource: class { addEventListener() {} removeEventListener() {} close() {} }, ResizeObserver: class { observe() {} unobserve() {} disconnect() {} } });

const TICKET = {
  id: "t-412", title: "Refunds retry three times, then ask staff", description: "", labels: ["ticket"], owner: "", state: "open",
  github: { repo: "Kiln/Shop", number: 412, url: "", state: "open", updated_at: "" }, kind: "work", status: "in_progress", priority: "normal",
  project: "shop", agent_id: null, parent_id: null, depends_on: [], due_at: null, created_by: "user", note: "", summary: "", error: "",
  created_at: "", updated_at: "", started_at: null, completed_at: null,
};

let calls: { method: string; url: string }[] = [];
globalThis.fetch = (async (url: string, init?: RequestInit) => {
  calls.push({ method: init?.method ?? "GET", url });
  const body = url.endsWith("/api/issues") ? [TICKET] : /\/api\/(agents|repos|deliveries\/summary)$/.test(url) ? [] : { ok: true };
  return new Response(JSON.stringify(body), { status: 200 });
}) as typeof fetch;
beforeEach(() => (calls = []));

let vite: ViteDevServer;
let MessageRow: (p: object) => ReactNode;
let SentToAgent: (p: object) => ReactNode;
let MemoryRouter: (p: object) => ReactNode;
let PrsContext: import("react").Context<object[]>;
let createRoot: typeof import("react-dom/client").createRoot;
before(async () => {
  ({ createRoot } = await import("react-dom/client"));
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
  ({ MessageRow, SentToAgent } = await vite.ssrLoadModule("/src/pages/agents/Chat.tsx"));
  ({ MemoryRouter } = await vite.ssrLoadModule("/test/withRouter.ts"));
  ({ PrsContext } = await vite.ssrLoadModule("/src/pages/agents/TaggedPrs.tsx"));
});
after(() => vite.close());

const lead = { id: "lead", name: "Kiln Lead", avatar: { svg: "" }, role: "lead", project: "shop" };
const reviewer = { id: "rev", name: "Kiln Reviewer", avatar: { svg: "" }, role: "reviewer", project: "shop" };
const noop = () => {};

const TEXT = "Please review PR #415 at head `3f9c2ab`:\n\n- `retry_refund()` waits 2s, 8s, then 30s.\n- A third failure marks the order `needs_staff`.\n\nCheck it against [the ticket](https://example.com/t) and report back.";
const msg = (meta: object, content = TEXT) => ({ id: 7, agent_id: "rev", role: "user", kind: "text", content, meta: { from_agent: { id: "lead", name: "Kiln Lead" }, ...meta }, created_at: "2026-12-12T14:14:00Z" });

function draw(m: object, me: object = reviewer) {
  const div = document.body.appendChild(document.createElement("div"));
  const row = h(MessageRow, { m, agent: me, agents: [lead, reviewer], grill: null, onClearWith: async () => {}, onReply: noop, onCopy: noop, onJump: noop });
  act(() => createRoot(div).render(h(MemoryRouter, null, row)));
  return div;
}

const settle = () => act(() => new Promise((r) => setTimeout(r, 100)));
const click = (el: Element) => act(() => void el.dispatchEvent(new dom.window.MouseEvent("click", { bubbles: true })));
const head = (div: Element) => div.querySelector(".border-b")!;

test("the head line names both agents as one phrase, with the Needs action mark, and no big sticker beside the card", () => {
  const div = draw(msg({ kind: "needs_action" }));
  assert.equal(head(div).querySelector(".sr-only")!.textContent, "Message from Kiln Lead to Kiln Reviewer,");
  assert.match(head(div).textContent!, /Kiln Lead→Kiln ReviewerNeeds action$/);
  assert.equal(head(div).querySelectorAll("img.sticker[width='16']").length, 2, "both 16px stickers");
  assert.ok(!div.textContent!.includes("KILN LEAD"), "no mono eyebrow above the card");
  assert.equal(div.querySelectorAll("img.sticker[width='26']").length, 0);
});

test("an FYI keeps its mark and note; a message with no stored kind has no mark", () => {
  const fyi = draw(msg({ fyi: true }));
  assert.equal(head(fyi).querySelector("button")!.textContent, "FYI");
  assert.match(head(fyi).textContent!, /delivered without waking Kiln Reviewer/);
  const old = draw(msg({}));
  assert.equal(head(old).querySelector(".sr-only")!.textContent, "Message from Kiln Lead to Kiln Reviewer");
  assert.match(head(old).textContent!, /Kiln Reviewer$/);
});

test("its text renders as Markdown: lists, inline code and links", () => {
  const div = draw(msg({ kind: "needs_action" }));
  const body = div.querySelector(".prose-chat")!;
  assert.equal(body.querySelectorAll("li").length, 2);
  assert.deepEqual([...body.querySelectorAll("code")].map((c) => c.textContent), ["3f9c2ab", "retry_refund()", "needs_staff"]);
  assert.equal(body.querySelector("a")!.getAttribute("href"), "https://example.com/t");
});

test("the ticket shows as a chip with its number and title that opens the issue", async () => {
  const div = draw(msg({ kind: "needs_action", ticket: "kiln/shop#412" }));
  await settle();
  const chip = div.querySelector<HTMLAnchorElement>("a[aria-label^='Issue']")!;
  assert.equal(chip.getAttribute("aria-label"), "Issue #412 Refunds retry three times, then ask staff");
  assert.equal(chip.getAttribute("href"), "/issues/t-412");
  const unknown = draw(msg({ kind: "needs_action", ticket: "kiln/api#9" }));
  await settle();
  assert.equal(unknown.querySelector("a[aria-label='Issue #9']")!.getAttribute("href"), "https://github.com/kiln/api/issues/9", "one Loft doesn't list opens on GitHub");
});

test("a long message is cut with Show all, which opens it in place and moves focus to the text", () => {
  const tall = Object.getOwnPropertyDescriptor(dom.window.HTMLElement.prototype, "scrollHeight");
  Object.defineProperty(dom.window.HTMLElement.prototype, "scrollHeight", { configurable: true, get() { return 600; } });
  try {
    const div = draw(msg({ kind: "needs_action" }));
    const body = div.querySelector<HTMLElement>(".prose-chat")!;
    assert.equal(body.style.maxHeight, "184px");
    const show = [...div.querySelectorAll("button")].find((b) => b.textContent === "Show all")!;
    click(show);
    assert.equal(body.style.maxHeight, "");
    assert.equal(document.activeElement, body);
    assert.ok(![...div.querySelectorAll("button")].some((b) => b.textContent === "Show all"), "the bar goes");
  } finally {
    if (tall) Object.defineProperty(dom.window.HTMLElement.prototype, "scrollHeight", tall);
    else delete (dom.window.HTMLElement.prototype as any).scrollHeight;
  }
  const nearly = Object.getOwnPropertyDescriptor(dom.window.HTMLElement.prototype, "scrollHeight");
  Object.defineProperty(dom.window.HTMLElement.prototype, "scrollHeight", { configurable: true, get() { return 230; } });
  try {
    const div = draw(msg({ kind: "needs_action" }));
    assert.ok(![...div.querySelectorAll("button")].some((b) => b.textContent === "Show all"), "a message just over the limit shows whole");
  } finally {
    if (nearly) Object.defineProperty(dom.window.HTMLElement.prototype, "scrollHeight", nearly);
    else delete (dom.window.HTMLElement.prototype as any).scrollHeight;
  }
  const short = draw(msg({ kind: "needs_action" }));
  assert.ok(![...short.querySelectorAll("button")].some((b) => b.textContent === "Show all"), "a message that fits has no bar");
});

test("a queued message keeps Cancel and Send now, named with the sender", async () => {
  const div = draw(msg({ kind: "needs_action" }), { ...reviewer, queued_messages: [7] });
  const cancel = div.querySelector("button[aria-label='Cancel this queued message from Kiln Lead']")!;
  assert.ok(div.querySelector("button[aria-label='Send this message from Kiln Lead now']"));
  click(cancel);
  await settle();
  assert.ok(calls.some((c) => c.method === "POST" && c.url.endsWith("/agents/rev/messages/7/cancel")));
  const sendNow = draw(msg({ kind: "needs_action" }), { ...reviewer, queued_messages: [7] }).querySelector("button[aria-label='Send this message from Kiln Lead now']")!;
  click(sendNow);
  await settle();
  assert.ok(calls.some((c) => c.method === "POST" && c.url.endsWith("/agents/rev/messages/7/send-now")));
});

test("a cancelled message stays, muted without strike-through and without its ticket chip", async () => {
  const div = draw(msg({ kind: "needs_action", ticket: "kiln/shop#412", cancelled: true }));
  await settle();
  const body = div.querySelector(".prose-chat")!;
  assert.match(body.className, /text-fg-3!/);
  assert.ok(!div.innerHTML.includes("line-through"));
  assert.equal(div.querySelector("a[aria-label^='Issue']"), null);
  assert.match(div.textContent!, /Cancelled, not sent to the agent/);
  assert.match(div.textContent!, /Copy to box/);
});

test("the sender's chat draws the same card, with Delivered under it and the names fading until the result", () => {
  const use = { id: 3, agent_id: "lead", role: "assistant", kind: "tool_use", content: "", meta: { name: "mcp__loft__message_agent", id: "u1", input: { agent: "rev", kind: "needs_action", ticket: "kiln/shop#412", text: TEXT } }, created_at: "" };
  const result = { id: 4, agent_id: "lead", role: "user", kind: "tool_result", content: "Queued: Kiln Reviewer is busy and will read it when its current run ends (message 7).", meta: { tool_use_id: "u1" }, created_at: "" };
  const div = document.body.appendChild(document.createElement("div"));
  act(() => createRoot(div).render(h(MemoryRouter, null, h(SentToAgent, { use, result, agent: lead, agents: [lead, reviewer] }))));
  assert.match(head(div).textContent!, /Kiln Lead→Kiln ReviewerNeeds action$/);
  assert.equal(div.querySelectorAll("li").length, 2);
  assert.match(div.textContent!, /Delivered$/);
  const pending = document.body.appendChild(document.createElement("div"));
  act(() => createRoot(pending).render(h(MemoryRouter, null, h(SentToAgent, { use, agent: lead, agents: [lead, reviewer] }))));
  assert.doesNotMatch(head(pending).className, /animate/, "the head line and its rule never scale or fade");
  assert.match(head(pending).querySelector("[aria-hidden]")!.className, /\banimate-pulse\b/, "the names fade, opacity only");
  assert.doesNotMatch(head(div).querySelector("[aria-hidden]")!.className, /animate/, "a send with a result is still");
});

test("the sender's card takes a ticket the agent sent as a number, and shows none on an FYI", async () => {
  const sent = (input: object) => {
    const use = { id: 5, agent_id: "lead", role: "assistant", kind: "tool_use", content: "", meta: { name: "mcp__loft__message_agent", id: "u2", input: { agent: "rev", text: "Build it.", ...input } }, created_at: "" };
    const result = { id: 6, agent_id: "lead", role: "user", kind: "tool_result", content: "Delivered. Kiln Reviewer is reading it now.", meta: { tool_use_id: "u2" }, created_at: "" };
    const div = document.body.appendChild(document.createElement("div"));
    act(() => createRoot(div).render(h(MemoryRouter, null, h(SentToAgent, { use, result, agent: lead, agents: [lead, reviewer] }))));
    return div;
  };
  const num = sent({ kind: "needs_action", ticket: 412 });
  await settle();
  assert.equal(num.querySelector("a[aria-label^='Issue']")!.getAttribute("aria-label"), "Issue #412 Refunds retry three times, then ask staff");
  assert.equal(sent({ kind: "needs_action", ticket: 0 }).querySelector(".chip")?.textContent, "issue#0", "a zero is still a ticket key, drawn as text");
  assert.equal(sent({ kind: "fyi", ticket: "kiln/shop#412" }).querySelector(".chip"), null);
});

test("a PR the message names gets its card under the message card, and none once the message is cancelled", () => {
  const pr = {
    id: "p415", agent_id: "dev", slug: "kiln/shop", number: 415, title: "Retry refunds", url: "https://github.com/kiln/shop/pull/415",
    state: "open", draft: false, mergeable: true, mergeable_state: "clean", head_ref: "b415", base_ref: "main", checked_at: new Date().toISOString(),
    checks: null, labels: [], merge_method: "squash", merge_methods: ["squash"], additions: 5, deletions: 2, changed_files: 1, commits: 1, comments: 0,
    behind_by: 0, merged_by: null, merged_at: null, closed_at: null, error: null,
  };
  const drawWithPrs = (m: object) => {
    const div = document.body.appendChild(document.createElement("div"));
    const row = h(MessageRow, { m, agent: reviewer, agents: [lead, reviewer], grill: null, onClearWith: async () => {}, onReply: noop, onCopy: noop, onJump: noop });
    act(() => createRoot(div).render(h(MemoryRouter, null, h(PrsContext.Provider, { value: [pr] }, row))));
    return div;
  };
  const live = drawWithPrs(msg({ kind: "needs_action" }));
  const text = live.textContent!;
  assert.ok(text.includes("Retry refunds"), "the PR card shows");
  assert.ok(text.indexOf("Retry refunds") > text.indexOf("report back."), "under the message text");
  assert.ok(!drawWithPrs(msg({ kind: "needs_action", cancelled: true })).textContent!.includes("Retry refunds"));
});
