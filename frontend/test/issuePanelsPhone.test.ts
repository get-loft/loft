// The issue view's "Hand this issue to an agent" and "Publish as a GitHub issue" panels fit a phone (#997), in jsdom:
// below `sm` the hand-off text takes its own row with the agent picker filling the row under it, and Publish's button
// takes its own row so the text keeps the width beside its icon; from `sm` up each is one row, as before.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h, type ReactNode } from "react";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "MouseEvent", "KeyboardEvent", "CustomEvent", "localStorage", "matchMedia"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });

let vite: ViteDevServer;
let HandOffCard: (p: object) => ReactNode;
let PublishCard: (p: object) => ReactNode;
let createRoot: typeof import("react-dom/client").createRoot;
before(async () => {
  ({ createRoot } = await import("react-dom/client"));
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
  ({ HandOffCard, PublishCard } = await vite.ssrLoadModule("/src/pages/TaskActions.tsx"));
});
after(() => vite.close());

test("on a phone the panel's text takes its own row and the picker the full width below it", () => {
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  const task = { id: "t1", title: "Fix it", project: "app", labels: [], github: { repo: "octo/app", number: 7 } };
  const agents = [{ id: "a1", name: "Loft Dev 2", role: "dev", project: "app", projects: ["app"] }];
  act(() => root.render(h(HandOffCard as any, { task, agents })));
  const row = div.querySelector("section > div")!;
  assert.match(row.className, /\bflex-wrap\b/);
  const text = [...row.children].find((c) => c.textContent?.includes("Hand this issue to an agent"))!;
  assert.deepEqual(text.className.split(" ").filter((c) => /basis|flex-1|min-w-0/.test(c)), ["min-w-0", "flex-1", "max-sm:basis-full"]);
  const picker = div.querySelector("select[aria-label='Agent to hand it to']")!;
  assert.ok(picker.classList.contains("max-sm:flex-1") && picker.classList.contains("min-w-0"), picker.className);
  act(() => root.unmount());
});

test("on a phone Publish's button takes its own row and the text keeps the row beside its icon", () => {
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  const task = { id: "t2", title: "Fix it", project: "loft", labels: [], owner: "" };
  for (const repo of [undefined, "octo/loft"]) {
    act(() => root.render(h(PublishCard as any, { task, repo, onEdit: () => {} })));
    const row = div.querySelector("section > div")!;
    assert.match(row.className, /\bflex-wrap\b/);
    const text = [...row.children].find((c) => c.textContent?.includes("Publish as a GitHub issue"))!;
    assert.ok(text.classList.contains("flex-1") && text.classList.contains("min-w-0") && !text.className.includes("basis-full"), text.className);
    const button = [...row.querySelectorAll("button")].find((b) => b.textContent?.includes("Publish to GitHub"))!;
    assert.ok(button.classList.contains("max-sm:basis-full") && button.classList.contains("max-sm:justify-center"), button.className);
  }
  act(() => root.unmount());
});
