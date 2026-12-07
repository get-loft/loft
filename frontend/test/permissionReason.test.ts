// A permission's reason in jsdom: Loft's sentence and the agent's reason under it (set_group) keep their line break, in
// the chat's card and on the Needs you card.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h, type ReactNode } from "react";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "MouseEvent", "KeyboardEvent", "CustomEvent", "localStorage", "matchMedia"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });

let vite: ViteDevServer;
let ItemCard: (p: object) => ReactNode;
let PermissionCard: (p: object) => ReactNode;
let MemoryRouter: (p: object) => ReactNode;
let createRoot: typeof import("react-dom/client").createRoot;
before(async () => {
  ({ createRoot } = await import("react-dom/client"));
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
  ({ ItemCard } = await vite.ssrLoadModule("/src/pages/NeedsYou.tsx"));
  ({ PermissionCard } = await vite.ssrLoadModule("/src/pages/agents/PermissionCard.tsx"));
  ({ MemoryRouter } = await vite.ssrLoadModule("/test/withRouter.ts"));
});
after(() => vite.close());

const reason = "Dev wants to merge the group Garden into the existing group Home.\nDev wants to rename the group Garden to Home.";
function render(el: ReactNode) {
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  act(() => root.render(h(MemoryRouter as any, {}, el)));
  return { div, unmount: () => act(() => root.unmount()) };
}
/** The paragraph holding the reason, and whether it shows its line break. */
function shown(div: Element) {
  const p = [...div.querySelectorAll("p")].find((e) => e.textContent?.includes("into the existing group Home."))!;
  return { text: p.textContent, breaks: p.classList.contains("whitespace-pre-line") };
}

test("the chat's permission card shows Loft's sentence and the agent's reason on two lines", () => {
  const req = { id: "p1", agent_id: "a1", tool_name: "SetGroup", input: { group: "Home", rename: "Garden" }, reason, status: "pending", source: "prompt", created_at: new Date().toISOString() };
  const { div, unmount } = render(h(PermissionCard as any, { req }));
  assert.deepEqual(shown(div), { text: `“${reason}”`, breaks: true });
  unmount();
});

test("the Needs you card shows them on two lines too", () => {
  const item = {
    id: "permission:p1", type: "permission", urgency: 3, agent: { id: "a1", name: "Dev" }, task_id: null, title: "Dev wants to use SetGroup",
    reason, text: "", created_at: new Date().toISOString(), age_seconds: 0, links: [], project: null, command: null, description: null,
    actions: [{ kind: "approve", label: "Allow once", method: "POST", path: "/api/permissions/p1", body: { decision: "allow_once" } }],
  };
  const { div, unmount } = render(h("ul", {}, h(ItemCard as any, { item, fresh: true, onDone: () => {} })));
  assert.deepEqual(shown(div), { text: reason, breaks: true });
  unmount();
});
