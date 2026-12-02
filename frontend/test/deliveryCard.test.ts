// A standalone ticket's Delivery card waits while its UI grill (`/grill-ui #N`) runs (#586), in jsdom against a fake API.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h, type ReactNode } from "react";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "MouseEvent", "KeyboardEvent", "CustomEvent", "localStorage", "matchMedia"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });
Object.assign(globalThis, { EventSource: class { addEventListener() {} removeEventListener() {} close() {} } });

let delivery: object = {};
globalThis.fetch = (async (url: string) => {
  const body = url.endsWith("/issues/t41/delivery") ? delivery : [];
  return new Response(JSON.stringify(body), { status: 200 });
}) as typeof fetch;

let vite: ViteDevServer;
let DeliveryCard: (p: object) => ReactNode;
let MemoryRouter: (p: object) => ReactNode;
let createRoot: typeof import("react-dom/client").createRoot;
before(async () => {
  ({ createRoot } = await import("react-dom/client"));
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
  ({ DeliveryCard } = await vite.ssrLoadModule("/src/pages/TaskActions.tsx"));
  ({ MemoryRouter } = await vite.ssrLoadModule("/test/withRouter.ts"));
});
after(() => vite.close());

const task = { id: "t41", title: "Empty state", project: "app", labels: ["ui"], github: { repo: "octo/app", number: 41 } };
const settle = () => act(() => new Promise((r) => setTimeout(r, 100)));
async function render() {
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  act(() => root.render(h(MemoryRouter as any, {}, h(DeliveryCard as any, { task }))));
  await settle();
  return { div, unmount: () => act(() => root.unmount()) };
}
const startButton = (div: Element) => [...div.querySelectorAll("button")].find((b) => /Start delivery/.test(b.textContent ?? ""))!;

test("while a standalone ticket's UI grill runs, Start delivery waits and links to the Designer's chat", async () => {
  delivery = { state: "planned", started: false, standalone: true, ui_grill: { agent_id: "d1", agent_name: "Iris" } };
  const { div, unmount } = await render();
  const button = startButton(div);
  assert.equal(button.disabled, true);
  assert.equal(button.title, "Start delivery waits for Iris's UI grill: it starts once that grill ends or is stopped.");
  const link = div.querySelector("[data-ui-grill-hold]")!;
  assert.equal(link.textContent, "UI grill in progress · open Iris's chat");
  assert.equal(link.getAttribute("href"), "/agents/d1");
  unmount();
});

test("with no UI grill running, Start delivery can be pressed", async () => {
  delivery = { state: "planned", started: false, standalone: true, ui_grill: null };
  const { div, unmount } = await render();
  assert.equal(startButton(div).disabled, false);
  assert.equal(div.querySelector("[data-ui-grill-hold]"), null);
  unmount();
});
