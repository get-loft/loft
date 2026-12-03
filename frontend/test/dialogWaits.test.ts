// Dialogs never wait behind static text (#913): skeleton rows while they load, the error when the load failed. In jsdom against a fake API.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h, type ReactNode } from "react";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "MouseEvent", "KeyboardEvent", "CustomEvent", "localStorage", "matchMedia", "getComputedStyle"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });
Object.assign(globalThis, { EventSource: class { addEventListener() {} removeEventListener() {} close() {} }, ResizeObserver: class { observe() {} unobserve() {} disconnect() {} } });

const TASK = {
  id: "t1", title: "Dialogs show work", description: "", labels: [], owner: "", state: "open", github: null, kind: "work", status: "ready", priority: "normal",
  project: "loft", agent_id: null, parent_id: null, depends_on: [], due_at: null, created_by: "user", note: "", summary: "", error: "",
  created_at: "", updated_at: "", started_at: null, completed_at: null,
};

// Each URL answers from `routes`: a body, or a status to fail with, or a promise the test settles itself.
const fail = (status: number, error: string) => new Response(JSON.stringify({ error }), { status });
let issues: Promise<Response> | Response = new Response("[]");
let comments: Response = fail(500, "comments are down");
let commands: Response = fail(500, "commands are down");
globalThis.fetch = (async (url: string) => {
  if (url.endsWith("/api/issues")) return issues;
  if (url.includes("/comments")) return comments.clone();
  if (url.endsWith("/agents/a1/commands")) return commands.clone();
  if (url.endsWith("/api/agents")) return new Response(JSON.stringify([{ id: "a1", name: "Dev", project: "loft", team: "" }]));
  if (url.endsWith("/info")) return new Response(JSON.stringify({ platform: "macos", features: [] }));
  return new Response("[]");
}) as typeof fetch;

let vite: ViteDevServer;
let IssueModal: (p: object) => ReactNode;
let HelpMenu: (p: object) => ReactNode;
let tasksList: { reload: () => Promise<void> };
let MemoryRouter: (p: object) => ReactNode;
let createRoot: typeof import("react-dom/client").createRoot;
before(async () => {
  ({ createRoot } = await import("react-dom/client"));
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
  ({ IssueModal } = await vite.ssrLoadModule("/src/pages/Tasks.tsx"));
  ({ HelpMenu } = await vite.ssrLoadModule("/src/components/HelpMenu.tsx"));
  ({ tasksList } = await vite.ssrLoadModule("/src/hooks/lists.ts"));
  ({ MemoryRouter } = await vite.ssrLoadModule("/test/withRouter.ts"));
});
after(() => vite.close());

const settle = () => act(() => new Promise((r) => setTimeout(r, 50)));
function render(node: ReactNode) {
  const div = document.body.appendChild(document.createElement("div"));
  act(() => createRoot(div).render(h(MemoryRouter as any, { initialEntries: ["/agents/a1"] }, node)));
  return div;
}
const dialog = () => document.querySelector('[role="dialog"]')!;
const click = (el: Element) => act(() => void el.dispatchEvent(new dom.window.MouseEvent("click", { bubbles: true })));

test("the issue modal shows skeleton rows while the issues load, the error when they fail, then the thread's error", async () => {
  let answer!: (r: Response) => void;
  issues = new Promise((r) => (answer = r));
  render(h(IssueModal as any, { id: "t1", onClose: () => {} }));
  await settle();
  assert.ok(dialog().querySelectorAll(".skeleton").length >= 4, "skeleton rows shaped like an issue");
  assert.doesNotMatch(dialog().textContent!, /Loading…/);

  await act(async () => answer(fail(500, "the server is down")));
  await settle();
  assert.equal(dialog().querySelectorAll(".skeleton").length, 0);
  assert.match(dialog().textContent!, /Couldn't load the issue: the server is down/);

  // The list loads after all; the thread's own request fails and says so instead of "Nothing yet".
  issues = new Response(JSON.stringify([TASK]));
  await act(() => tasksList.reload());
  await settle();
  assert.match(dialog().textContent!, /Dialogs show work/);
  assert.match(dialog().textContent!, /Couldn't load the thread: comments are down/);
  assert.doesNotMatch(dialog().textContent!, /Nothing yet/);
  document.body.innerHTML = "";
});

test("Chat commands says when the commands didn't load, instead of an empty list", async () => {
  const div = render(h(HelpMenu as any, { live: true }));
  await settle();
  click(div.querySelector('button[aria-label="Help"]')!);
  click([...div.querySelectorAll('[role="menuitem"]')].find((i) => i.textContent!.trim().startsWith("Chat commands"))!);
  await settle();
  assert.match(dialog().textContent!, /Couldn't load the commands: commands are down/);
  assert.equal(dialog().querySelectorAll(".skeleton").length, 0);
  document.body.innerHTML = "";
});
