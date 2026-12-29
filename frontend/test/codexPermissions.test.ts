// What an agent on Codex shows about permissions: it runs without asking, so its settings offer only that and Plan only,
// and switching or creating one says so first (#895). In jsdom, with the server stubbed.
import { after, before, beforeEach, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h, type ReactNode } from "react";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, localStorage: dom.window.localStorage, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Element", "Node", "Event", "MouseEvent", "KeyboardEvent", "CustomEvent"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });
Object.assign(globalThis, { EventSource: class { addEventListener() {} removeEventListener() {} close() {} } });

const HARNESSES = [
  { id: "claude", label: "Claude Code", installed: true, names: {}, models: [{ id: "sonnet", label: "Sonnet", description: "", efforts: ["low", "high"] }] },
  { id: "codex", label: "Codex", installed: true, names: {}, models: [{ id: "gpt-a", label: "GPT A", description: "", efforts: ["low", "high"] }] },
];
let saved: Record<string, unknown>[] = [];
globalThis.fetch = (async (url: string, init?: RequestInit) => {
  if (init?.method === "PATCH" || init?.method === "POST") saved.push(JSON.parse(String(init.body ?? "{}")));
  const v = init?.method === "PATCH" ? {} : url.endsWith("/harnesses") ? HARNESSES : url.includes("/org") ? { on: false } : [];
  return new Response(JSON.stringify(v), { status: 200, headers: { "content-type": "application/json" } });
}) as typeof fetch;

let vite: ViteDevServer;
let mods: Record<string, any>;
let createRoot: typeof import("react-dom/client").createRoot;
before(async () => {
  ({ createRoot } = await import("react-dom/client"));
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
  mods = Object.assign({}, ...await Promise.all(["/src/pages/agents/Inspector.tsx", "/src/pages/agents/NewAgentDialog.tsx", "/test/withRouter.ts"].map((p) => vite.ssrLoadModule(p))));
});
after(() => vite.close());

const settle = () => act(async () => { for (let i = 0; i < 5; i++) await new Promise((r) => setTimeout(r)); });
let unmount = () => {};
beforeEach(() => {
  unmount();
  saved = [];
});
async function mount(node: ReactNode) {
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  act(() => root.render(h(mods.MemoryRouter, null, node)));
  unmount = () => {
    act(() => root.unmount());
    div.remove();
    unmount = () => {};
  };
  await settle();
  return div;
}

const base = {
  id: "a1", name: "Moss", harness: "claude", model: "sonnet", effort: "", avatar: { svg: "<svg/>" }, group: "", projects: [], permission_mode: "auto", personality: "", prompt: "",
  allowed_tools: ["mcp__gh"], disallowed_tools: [], mcp_servers: { gh: {}, db: {} },
};
const CODEX = { harness: "codex", model: "gpt-a" };
/** The agent's settings, on Config. */
async function settings(over: object) {
  const div = await mount(h(mods.Inspector, { agent: { ...base, ...over }, groups: [], projects: [], perms: [], lastOfTeam: false, onCleared: () => {} }));
  const field = () => [...div.querySelectorAll("label")].find((l) => l.querySelector(".eyebrow")?.textContent === "Permission mode")!;
  return {
    div,
    text: () => field().textContent!,
    modes: () => [...field().querySelectorAll("button")].map((b) => b.firstChild!.textContent),
    picked: () => [...field().querySelectorAll('button[aria-pressed="true"]')].map((b) => b.firstChild!.textContent),
    pick: (label: string) => act(() => [...field().querySelectorAll("button")].find((b) => b.firstChild!.textContent === label)!.click()),
    harness: (id: string) => choose([...div.querySelectorAll("select")].find((s) => [...s.options].some((o) => o.value === "codex"))!, id),
    save: () => press(div, "Save changes"),
  };
}
const choose = (s: HTMLSelectElement, v: string) => act(() => {
  s.value = v;
  s.dispatchEvent(new dom.window.Event("change", { bubbles: true }));
});
const press = (at: Element, label: string) => act(() => [...at.querySelectorAll("button")].find((b) => b.textContent!.trim() === label)!.click());
const dialog = () => document.querySelector('[role="dialog"]');
const NEVER_ASKS = /On Codex, Moss never asks for permission: it runs without your approval, writes only in its workspace, and has network access\./;
const FIVE = ["Auto", "Ask", "Accept edits", "Plan only", "Bypass"];
const TWO = ["Runs without asking", "Plan only"];

test("an agent on Codex has only Plan only and the mode that runs without asking", async () => {
  const s = await settings(CODEX);
  assert.deepEqual(s.modes(), TWO);
  assert.match(s.text(), /It doesn't ask for approval\. It writes only in its workspace, and has network access\./);
  assert.doesNotMatch(s.div.textContent!, /classifier|asked in chat|prompts you/);
});

test("whatever mode it was saved with, it shows the one it really runs in", async () => {
  for (const permission_mode of ["auto", "default", "acceptEdits", "bypassPermissions"]) {
    assert.deepEqual((await settings({ ...CODEX, permission_mode })).picked(), ["Runs without asking"], permission_mode);
    unmount();
  }
  assert.deepEqual((await settings({ ...CODEX, permission_mode: "plan" })).picked(), ["Plan only"]);
});

test("its Access tab doesn't say Codex asks in chat", async () => {
  const access = async (over: object) => {
    const { div } = await settings(over);
    act(() => div.querySelector<HTMLElement>('[role="tab"][aria-label="Access"]')!.click());
    const text = div.textContent!;
    unmount();
    return text;
  };
  const codex = await access(CODEX);
  assert.doesNotMatch(codex, /asked in chat|· asks|Always blocked/);
  assert.match(codex, /gh · allowed/);
  assert.match(codex, /db · refused/);
  const bypass = await access({ ...CODEX, permission_mode: "bypassPermissions" });
  assert.match(bypass, /db · allowed/);
  assert.doesNotMatch(bypass, /refuses/);
  const claude = await access({});
  assert.match(claude, /Anything else is asked in chat/);
  assert.match(claude, /db · asks/);
  assert.match(claude, /Always blocked, even when bypassing permissions/);
});

test("an agent on Claude Code keeps its five modes and their texts", async () => {
  const s = await settings({});
  assert.deepEqual(s.modes(), FIVE);
  assert.deepEqual(s.picked(), ["Auto"]);
  for (const t of [
    "Recommended. A safety classifier approves routine actions; risky ones are blocked or asked in chat.", "Anything outside the allowed list prompts you in chat.",
    "File edits in the workspace are auto-approved.", "Read-only: the agent can explore and plan, not change anything.", "Everything is allowed. Only for agents you fully trust.",
  ]) assert.ok(s.text().includes(t), t);
});

test("saving a switch to Codex asks first, and Cancel saves nothing", async () => {
  const s = await settings({ permission_mode: "acceptEdits" });
  s.harness("codex");
  assert.deepEqual(s.modes(), TWO, "the modes it will have");
  assert.match(s.div.querySelector('[role="alert"]')!.textContent!, NEVER_ASKS);
  s.save();
  assert.match(dialog()!.textContent!, NEVER_ASKS);
  assert.match(dialog()!.textContent!, /starts a new session/);
  press(dialog()!, "Cancel");
  await settle();
  assert.ok(!dialog());
  assert.deepEqual(saved, []);
  s.save();
  press(dialog()!, "Switch and save");
  await settle();
  assert.equal(saved.length, 1);
  assert.deepEqual([saved[0].harness, saved[0].permission_mode], ["codex", "acceptEdits"], "its own mode stays, for when it goes back");
});

test("an agent in Plan only is told it stays read-only on Codex", async () => {
  const s = await settings({ permission_mode: "plan" });
  s.harness("codex");
  s.save();
  assert.match(dialog()!.textContent!, /On Codex, Moss never asks for permission\. In Plan only it reads and changes nothing\./);
  assert.doesNotMatch(dialog()!.textContent!, /network access/);
});

test("going back to Claude Code says it starts a new session, and gives back the mode it had", async () => {
  const s = await settings({ ...CODEX, permission_mode: "acceptEdits" });
  s.pick("Plan only");
  assert.deepEqual(s.picked(), ["Plan only"]);
  s.pick("Runs without asking");
  s.harness("claude");
  assert.deepEqual(s.modes(), FIVE);
  assert.deepEqual(s.picked(), ["Accept edits"]);
  s.save();
  assert.match(dialog()!.textContent!, /starts a new session/);
  assert.doesNotMatch(dialog()!.textContent!, /permission/);
  press(dialog()!, "Switch and save");
  await settle();
  assert.deepEqual([saved[0].harness, saved[0].permission_mode], ["claude", "acceptEdits"]);
});

test("a save that keeps the harness doesn't ask", async () => {
  const s = await settings(CODEX);
  s.pick("Plan only");
  s.save();
  await settle();
  assert.ok(!dialog());
  assert.equal(saved[0].permission_mode, "plan");
});

test("creating an agent on Codex shows the same warning", async () => {
  await mount(h(mods.NewAgentDialog, { groups: [], projects: [], onClose: () => {}, onImport: () => {}, onCreated: () => {} }));
  const d = dialog()!;
  assert.doesNotMatch(d.textContent!, /never asks for permission/);
  choose([...d.querySelectorAll("select")].find((s) => [...s.options].some((o) => o.value === "codex"))!, "codex");
  assert.match(d.textContent!, /On Codex, this agent never asks for permission: it runs without your approval, writes only in its workspace, and has network access\./);
});
