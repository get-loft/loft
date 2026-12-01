// Loft issue links in the web chat show a preview card (#801), in jsdom against a fake API.
import { after, before, beforeEach, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h, type ReactNode } from "react";
import { issueIdFrom, issueIds } from "../src/lib/issueLinks.ts";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "localStorage", "matchMedia"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });
Object.assign(globalThis, { EventSource: class { addEventListener() {} removeEventListener() {} close() {} } });

const task = (id: string, o: object) => ({
  id, title: id, description: "", labels: [], owner: "", state: "open", github: null, kind: "work", status: "todo", priority: "normal",
  project: "loft", agent_id: null, parent_id: null, depends_on: [], due_at: null, created_by: "user", note: "", summary: "", error: "",
  created_at: "", updated_at: "", started_at: null, completed_at: null, ...o,
});
const SPEC = task("spec-1", { title: "Loft issue links", labels: ["spec"], github: { repo: "octo/loft", number: 798, url: "", state: "open", updated_at: "", sub_total: 4 } });
const TICKET = task("tick-1", { title: "Issue cards on the web", labels: ["ticket"], parent_id: "spec-1", status: "in_progress" });

let calls: { method: string; url: string }[] = [];
let started = false;
globalThis.fetch = (async (url: string, init?: RequestInit) => {
  const method = init?.method ?? "GET";
  calls.push({ method, url });
  const body = url.endsWith("/api/issues") ? [SPEC, TICKET]
    : url.endsWith("/spec-1/start-delivery") ? ((started = true), { ok: true, duplicate: false, ticket: 801, state: "running", started: true })
    : url.endsWith("/spec-1/delivery") ? (started ? { state: "running", started: true } : null)
    : {};
  return new Response(JSON.stringify(body), { status: 200 });
}) as typeof fetch;
beforeEach(() => (calls = []));

let vite: ViteDevServer;
let MessageIssues: (p: object) => ReactNode;
let MD_COMPONENTS: any;
let Markdown: any;
let MemoryRouter: (p: object) => ReactNode;
let Routes: (p: object) => ReactNode;
let Route: (p: object) => ReactNode;
let createRoot: typeof import("react-dom/client").createRoot;
before(async () => {
  ({ createRoot } = await import("react-dom/client"));
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
  ({ MessageIssues } = await vite.ssrLoadModule("/src/pages/agents/IssueCard.tsx"));
  ({ MD_COMPONENTS } = await vite.ssrLoadModule("/src/pages/agents/Chat.tsx"));
  ({ default: Markdown } = await vite.ssrLoadModule("react-markdown"));
  ({ MemoryRouter, Routes, Route } = await vite.ssrLoadModule("/test/withRouter.ts"));
});
after(() => vite.close());

const settle = () => act(() => new Promise((r) => setTimeout(r, 150)));

/** A chat message's text with its issue cards, on a router that names the page it lands on. */
async function message(text: string) {
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  const page = h("div", null, h(Markdown, { components: MD_COMPONENTS }, text), h(MessageIssues, { text }));
  act(() => root.render(h(MemoryRouter, { initialEntries: ["/agents/a"] }, h(Routes, null,
    h(Route, { path: "/agents/a", element: page }),
    h(Route, { path: "/issues/:id", element: h("p", { id: "landed" }, "issue page") }),
  ))));
  await settle();
  return { div, unmount: () => act(() => root.unmount()) };
}

test("a link is a Loft issue's when its path is /issues/<id>, relative or a full Loft URL", () => {
  assert.equal(issueIdFrom("/issues/spec-1"), "spec-1");
  assert.equal(issueIdFrom("http://my-mac.ts.net:4000/issues/t1?x=1"), "t1");
  assert.equal(issueIdFrom("https://github.com/octo/loft/issues/42"), undefined);
  for (const no of ["/issues/t1/comments", "/issues/", "loft://issues/t1", "issues/t1", "/agents/dev"]) assert.equal(issueIdFrom(no), undefined, no);
  assert.deepEqual(issueIds("[a](/issues/t2) see https://x.ts.net/issues/t1 and [b](/issues/t2) /issues/t9 in plain text"), ["t2", "t1"]);
});

test("a spec waiting for its Delivery shows its fields and Start delivery, which starts it", async () => {
  started = false;
  const { div, unmount } = await message("Start [Loft issue links](/issues/spec-1) when you can.");
  const card = div.querySelector('[data-issue-card="spec-1"]')!;
  assert.ok(card, div.innerHTML);
  const text = card.textContent!;
  for (const s of ["Spec", "octo/loft#798", "Loft issue links", "loft", "4 tickets", "Start delivery"]) assert.ok(text.includes(s), `${s} in ${text}`);
  const startBtn = [...card.querySelectorAll("button")].find((b) => b.textContent === "Start delivery")!;
  act(() => startBtn.click());
  await settle();
  assert.ok(calls.some((c) => c.method === "POST" && c.url.endsWith("/issues/spec-1/start-delivery")), JSON.stringify(calls));
  assert.ok(![...card.querySelectorAll("button")].some((b) => b.textContent === "Start delivery"), "gone once it started");
  unmount();
});

test("a ticket's card names its parent and no Start delivery; tapping it opens the issue", async () => {
  const { div, unmount } = await message("Done: [Issue cards on the web](/issues/tick-1)");
  const card = div.querySelector('[data-issue-card="tick-1"]')!;
  const text = card.textContent!;
  for (const s of ["Ticket", "Issue cards on the web", "Part of Loft issue links"]) assert.ok(text.includes(s), `${s} in ${text}`);
  assert.equal(card.querySelector("button"), null);
  act(() => (card.querySelector('a[href="/issues/tick-1"]') as HTMLElement).click());
  assert.ok(div.querySelector("#landed"), "on the issue page");
  unmount();
});

test("a link to an issue Loft doesn't list stays a plain link, with no card", async () => {
  const { div, unmount } = await message("See [the old one](/issues/gone-9).");
  assert.equal(div.querySelector("[data-issue-card]"), null);
  const a = div.querySelector("a")!;
  assert.equal(a.textContent, "the old one");
  assert.equal(a.getAttribute("href"), "/issues/gone-9");
  unmount();
});
