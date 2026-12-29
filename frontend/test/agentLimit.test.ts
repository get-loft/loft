// Settings › General › Agents' limit on agents creating agents (#1338), in jsdom with `api` stubbed: its value, saving
// it with the page's Save, and a refused number.
import { after, afterEach, before, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h } from "react";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/settings/general", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "MouseEvent", "KeyboardEvent", "CustomEvent", "localStorage", "requestAnimationFrame", "cancelAnimationFrame"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });
Object.assign(globalThis, { EventSource: class { addEventListener() {} removeEventListener() {} close() {} }, ResizeObserver: class { observe() {} disconnect() {} }, IntersectionObserver: class { observe() {} disconnect() {} } });
globalThis.fetch = (async () => new Response(JSON.stringify({ platform: "macos", features: [] }), { status: 200 })) as typeof fetch;

let vite: ViteDevServer;
let api: any;
let createRoot: typeof import("react-dom/client").createRoot;
/** The server's limit (undefined: an older server's settings) and what was sent to it. */
let limit: number | undefined;
let sent: any[] = [];
const settings = () => ({ settings: { projects_dir: "~/dev", claude_bin: "claude", ssh_host: "", auto_update: true, messaging_rules: true, max_agents: limit }, github_token_set: false, restart_fields: [], pending_restart: [], running_agents: 0 });
before(async () => {
  ({ createRoot } = await import("react-dom/client"));
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
  ({ api } = await vite.ssrLoadModule("/src/lib/api.ts"));
  for (const k of Object.keys(api)) if (typeof api[k] === "function" && k !== "info") api[k] = () => new Promise(() => {});
  api.org = async () => ({ on: false });
  api.settings = async () => settings();
  api.saveSettings = async (s: any) => {
    sent.push(s);
    limit = s.max_agents;
    return settings();
  };
});
after(() => vite.close());
const mounted: (() => unknown)[] = [];
afterEach(async () => {
  for (const unmount of mounted.splice(0)) await unmount();
});

const flush = () => act(async () => new Promise((r) => setTimeout(r, 15)));
async function render(saved: number | undefined) {
  limit = saved;
  sent = [];
  const { MemoryRouter, Routes, Route } = await vite.ssrLoadModule("/test/withRouter.ts");
  const { default: SettingsPage } = await vite.ssrLoadModule("/src/pages/Settings.tsx");
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  mounted.push(() => act(() => root.unmount()));
  await act(async () => root.render(h(MemoryRouter, { initialEntries: ["/settings/general"] }, h(Routes, null, h(Route, { path: "/settings/:page", element: h(SettingsPage) })))));
  await flush();
  const card = div.querySelector<HTMLElement>("#agents")!;
  const label = [...card.querySelectorAll("label")].find((l) => l.textContent === "Agent limit")!;
  const input = document.getElementById(label.htmlFor) as HTMLInputElement;
  const type = (v: string) =>
    act(async () => {
      Object.getOwnPropertyDescriptor(dom.window.HTMLInputElement.prototype, "value")!.set!.call(input, v);
      input.dispatchEvent(new dom.window.Event("input", { bubbles: true }));
    });
  const save = async () => {
    await act(async () => [...div.querySelectorAll("button")].find((b) => b.textContent === "Save")!.click());
    await flush();
  };
  return { div, card, input, type, save };
}

test("the field shows the saved limit, and says what it limits", async () => {
  const c = await render(80);
  assert.equal(c.input.value, "80");
  assert.match(c.card.textContent!, /With this many agents in Loft, agents can't create more\. You can always create one from the dashboard\./);
  assert.equal((await render(undefined)).input.value, "60", "the default");
});

test("a new limit is saved with the page's Save", async () => {
  const c = await render(60);
  await c.type("62");
  assert.deepEqual(sent, [], "nothing sent while typing");
  assert.match(c.div.textContent!, /Unsaved changes/);
  await c.save();
  assert.equal(sent.length, 1);
  assert.equal(sent[0].max_agents, 62);
  assert.equal(c.input.value, "62");
  assert.doesNotMatch(c.div.textContent!, /Unsaved changes/);
});

test("a number out of range, a fraction or an empty field says the range and is never sent", async () => {
  const c = await render(60);
  for (const bad of ["0", "-5", "1.5", "1001", ""]) {
    await c.type(bad);
    assert.match(c.card.textContent!, /The agent limit must be a whole number from 1 to 1000/, bad);
    assert.equal(c.input.getAttribute("aria-invalid"), "true", bad);
    await c.save();
    assert.deepEqual(sent, [], bad);
  }
  assert.equal(limit, 60, "the saved number stays");
  await c.type("1000");
  assert.doesNotMatch(c.card.textContent!, /must be a whole number/);
  await c.save();
  assert.equal(sent[0].max_agents, 1000);
});
