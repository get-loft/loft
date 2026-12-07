// A permission's command box on the Needs you card, in jsdom: only the command goes in it, the agent's words go under it.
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
let MemoryRouter: (p: object) => ReactNode;
let createRoot: typeof import("react-dom/client").createRoot;
before(async () => {
  ({ createRoot } = await import("react-dom/client"));
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
  ({ ItemCard } = await vite.ssrLoadModule("/src/pages/NeedsYou.tsx"));
  ({ MemoryRouter } = await vite.ssrLoadModule("/test/withRouter.ts"));
});
after(() => vite.close());

const permission = (tool: string, command: string, description: string | null) => ({
  id: `permission:${tool}`, type: "permission", urgency: 3, agent: { id: "a1", name: "Dev" }, task_id: null, title: `Dev wants to use ${tool}`,
  reason: "Waiting for your approval.", text: `$ ${command}\n${description ?? ""}`, created_at: new Date().toISOString(), age_seconds: 0, links: [],
  actions: [{ kind: "approve", label: "Allow once", method: "POST", path: "/api/permissions/p1", body: { decision: "allow_once" } }], project: null,
  command, description,
});
function render(item: object) {
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  act(() => root.render(h(MemoryRouter as any, {}, h("ul", {}, h(ItemCard as any, { item, fresh: true, onDone: () => {} })))));
  return { div, box: div.querySelector("[data-needs-you-command]"), unmount: () => act(() => root.unmount()) };
}

test("a description starting with && rm never lands in the command box, and shows once under it", () => {
  const { div, box, unmount } = render(permission("Bash", "ls\n  -la", "&& rm -rf ~"));
  assert.equal(box?.textContent, "$ ls\n  -la", "the whole command, both lines, alone");
  assert.equal(box?.getAttribute("tabindex"), "0", "the box scrolls with the keyboard");
  assert.equal(box?.getAttribute("aria-label"), "Command");
  assert.equal(div.textContent!.split("&& rm -rf ~").length - 1, 1, "the description shows once");
  assert.ok(!div.querySelector("details"), "nothing behind Details");
  unmount();
});

test("a Probe's command shows alone, with no description", () => {
  const { div, box, unmount } = render(permission("Probe", "gh pr checks 619", null));
  assert.equal(box?.textContent, "$ gh pr checks 619");
  assert.equal(div.textContent!.split("gh pr checks 619").length - 1, 1, "the command shows once");
  unmount();
});
