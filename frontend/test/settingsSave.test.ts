// What Settings' Save sends (#1355), in jsdom with a server that keeps what a save leaves out, as the real one does:
// only what the user changed, so a page opened earlier never puts an older value back.
import { after, afterEach, before, beforeEach, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h } from "react";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/settings/general", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "MouseEvent", "KeyboardEvent", "CustomEvent", "localStorage", "requestAnimationFrame", "cancelAnimationFrame"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });
let stream: any;
Object.assign(globalThis, { EventSource: class { constructor() { stream = this; } addEventListener() {} removeEventListener() {} close() {} }, ResizeObserver: class { observe() {} disconnect() {} }, IntersectionObserver: class { observe() {} disconnect() {} } });
globalThis.fetch = (async () => new Response(JSON.stringify({ platform: "macos", features: [] }), { status: 200 })) as typeof fetch;

let vite: ViteDevServer;
let api: any;
let createRoot: typeof import("react-dom/client").createRoot;
/** The server's settings and token, and the bodies sent to it. */
let server: any;
let token: string;
let sent: any[];
/** Holds the server's answers until it resolves, for what happens while a save runs. */
let held: Promise<void> | undefined;
const view = () => ({ settings: { ...server, github_token: "" }, github_token_set: token !== "", restart_fields: ["projects_dir"], pending_restart: [], running_agents: 0 });
before(async () => {
  ({ createRoot } = await import("react-dom/client"));
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
  ({ api } = await vite.ssrLoadModule("/src/lib/api.ts"));
  for (const k of Object.keys(api)) if (typeof api[k] === "function" && k !== "info") api[k] = () => new Promise(() => {});
  api.org = async () => ({ on: false });
  api.settings = async () => view();
  api.backups = async () => ({ dir: "/Users/me/Backups", icloud: null, last: null, error: null });
  api.saveSettings = async (body: any) => {
    // As it goes over the wire: what's undefined is left out.
    const { github_token, ...rest } = JSON.parse(JSON.stringify(body));
    sent.push(JSON.parse(JSON.stringify(body)));
    await held;
    if (rest.backup_dir === "/refused") throw new Error("Backups can't go there");
    server = { ...server, ...rest };
    if (github_token !== undefined) token = github_token;
    return view();
  };
});
after(() => vite.close());
beforeEach(() => {
  server = { projects_dir: "~/dev", claude_bin: "claude", ssh_host: "demo-mac", auto_update: true, update_from: "", messaging_rules: true, max_agents: 60, backup_dir: "/Volumes/Demo", upload_types: ["log", "txt"], disk_writes_day_gb: null, ci_slots: 1, heavy_jobs: 2 };
  token = "saved";
  sent = [];
  held = undefined;
});
const mounted: (() => unknown)[] = [];
afterEach(async () => {
  for (const unmount of mounted.splice(0)) await unmount();
});

const flush = () => act(async () => new Promise((r) => setTimeout(r, 15)));
/** Settings open in a tab of its own, at `page`. */
async function tab(page = "general") {
  const { MemoryRouter, Routes, Route } = await vite.ssrLoadModule("/test/withRouter.ts");
  const { default: SettingsPage } = await vite.ssrLoadModule("/src/pages/Settings.tsx");
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  mounted.push(() => act(() => root.unmount()));
  await act(async () => root.render(h(MemoryRouter, { initialEntries: [`/settings/${page}`] }, h(Routes, null, h(Route, { path: "/settings/:page", element: h(SettingsPage) })))));
  await flush();
  const input = (label: string) =>
    div.querySelector<HTMLInputElement>(`input[aria-label='${label}']`) ?? (document.getElementById([...div.querySelectorAll("label")].find((l) => l.textContent === label)!.htmlFor) as HTMLInputElement);
  const type = (label: string, v: string) =>
    act(async () => {
      Object.getOwnPropertyDescriptor(dom.window.HTMLInputElement.prototype, "value")!.set!.call(input(label), v);
      input(label).dispatchEvent(new dom.window.Event("input", { bubbles: true }));
    });
  const click = async (name: string) => {
    await act(async () => [...div.querySelectorAll("button")].find((b) => b.textContent === name)!.click());
    await flush();
  };
  const limit = async (n: string) => {
    await type("Agent limit", n);
    await act(async () => void input("Agent limit").dispatchEvent(new dom.window.KeyboardEvent("keydown", { key: "Enter", bubbles: true })));
    await flush();
  };
  return { div, input, type, click, limit, unsaved: () => /Unsaved changes/.test(div.textContent!) };
}
/** An agent changed: every open tab reads the settings again. */
const agentUpdated = async () => {
  await act(async () => void stream.onmessage({ data: JSON.stringify({ type: "agent_updated", agent: { id: "dev" } }) }));
  await flush();
};

test("two tabs: the limit saved in one stays when the other, opened before, saves another setting", async () => {
  const older = await tab();
  const newer = await tab();
  await newer.limit("100");
  await older.type("SSH host", "studio");
  await older.click("Save");
  assert.deepEqual(sent, [{ max_agents: 100 }, { ssh_host: "studio" }]);
  assert.deepEqual([server.max_agents, server.ssh_host], [100, "studio"]);
  assert.equal(older.input("Agent limit").value, "100", "the older tab shows it once it saved");
  // And the other way round: the limit saved from a tab that has the older SSH host.
  await newer.limit("120");
  assert.deepEqual([server.max_agents, server.ssh_host], [120, "studio"]);
});

test("a tab nobody touched follows what another saved, with no unsaved changes", async () => {
  const older = await tab();
  Object.assign(server, { max_agents: 100, ssh_host: "studio" });
  await agentUpdated();
  assert.deepEqual([older.input("Agent limit").value, older.input("SSH host").value, older.unsaved()], ["100", "studio", false]);
});

test("saving the limit leaves the page's other changes unsaved, as they were", async () => {
  const c = await tab();
  await c.type("SSH host", "studio");
  await c.limit("100");
  assert.deepEqual([sent, c.input("SSH host").value, c.unsaved()], [[{ max_agents: 100 }], "studio", true]);
  await c.click("Discard");
  assert.deepEqual([c.input("SSH host").value, c.input("Agent limit").value, c.unsaved()], ["demo-mac", "100", false]);
});

test("a setting put back as it was isn't a change, and an emptied one is sent empty", async () => {
  const c = await tab();
  await c.type("Claude command", "claude2");
  await c.type("Claude command", "claude");
  assert.equal(c.unsaved(), false);
  // Nor once another tab saves a new one.
  server.claude_bin = "claude3";
  await agentUpdated();
  assert.deepEqual([c.input("Claude command").value, c.unsaved()], ["claude3", false]);
  await c.type("SSH host", "");
  await c.click("Save");
  assert.deepEqual([sent, server.ssh_host, c.unsaved()], [[{ ssh_host: "" }], "", false]);
});

test("the sweep before an update is off until turned on, stays after a reload, and shows only with automatic updates", async () => {
  const toggle = (div: Element, label: string) => [...div.querySelectorAll<HTMLElement>("[role=switch]")].find((s) => document.getElementById(s.getAttribute("aria-labelledby")!)!.textContent === label);
  const on = (div: Element) => toggle(div, "Sweep before restarting")?.getAttribute("aria-checked");
  const flip = async (div: Element, label: string) => {
    await act(async () => toggle(div, label)!.click());
    await flush();
  };
  const c = await tab("updates");
  assert.equal(on(c.div), "false");
  await flip(c.div, "Sweep before restarting");
  await c.click("Save");
  assert.deepEqual([sent, c.unsaved()], [[{ sweep_before_update: true }], false]);
  assert.equal(on((await tab("updates")).div), "true", "after a reload");
  // Hidden with automatic updates off, and an unsaved change to it isn't saved unseen.
  await flip(c.div, "Sweep before restarting");
  await flip(c.div, "Install updates automatically");
  assert.equal(on(c.div), undefined);
  await c.click("Save");
  assert.deepEqual([sent[1], server.sweep_before_update], [{ auto_update: false }, true]);
});

test("the token goes only when typed or removed", async () => {
  const c = await tab("accounts");
  await c.type("GitHub token", "ghp_demo");
  await c.click("Save");
  assert.deepEqual([sent, token, c.unsaved()], [[{ github_token: "ghp_demo" }], "ghp_demo", false]);
  await c.click("Remove");
  await c.click("Save");
  assert.deepEqual([sent.at(-1), token], [{ github_token: "" }, ""]);
});

test("the file types and the backups folder each go on their own; a refused folder stays to fix", async () => {
  const c = await tab();
  await c.type("File types", "log, csv");
  await c.click("Save");
  assert.deepEqual([sent, c.unsaved()], [[{ upload_types: ["log", "csv"] }], false]);
  const b = await tab("updates");
  await b.type("Backups folder", "/refused");
  await b.click("Save");
  assert.match(b.div.querySelector("#backups")!.textContent!, /Backups can't go there/);
  assert.deepEqual([b.input("Backups folder").value, b.unsaved(), server.backup_dir], ["/refused", true, "/Volumes/Demo"]);
  await b.type("Backups folder", "");
  await b.click("Save");
  assert.deepEqual([sent.at(-1), server.backup_dir, b.unsaved()], [{ backup_dir: "" }, "", false]);
});

/** Clicks Save, runs `meanwhile` before the server answers, then lets it answer. */
const whileSaving = async (c: Awaited<ReturnType<typeof tab>>, meanwhile: () => Promise<unknown>) => {
  let answer!: () => void;
  held = new Promise((r) => (answer = r));
  await c.click("Save");
  await meanwhile();
  held = undefined;
  await act(async () => answer());
  await flush();
};

test("a setting changed again while its save runs stays as an unsaved change, also when put back as it was", async () => {
  const c = await tab();
  await c.type("SSH host", "studio");
  await whileSaving(c, () => c.type("SSH host", "attic"));
  assert.deepEqual([server.ssh_host, c.input("SSH host").value, c.unsaved()], ["studio", "attic", true]);
  await whileSaving(c, async () => {
    await c.type("SSH host", "studio");
    // The settings read meanwhile are still the ones from before the save.
    await agentUpdated();
  });
  assert.deepEqual([server.ssh_host, c.input("SSH host").value, c.unsaved()], ["attic", "studio", true]);
  await c.click("Save");
  assert.deepEqual([sent.at(-1), c.unsaved()], [{ ssh_host: "studio" }, false]);
});

test("a token typed while another saves stays, to save next", async () => {
  const c = await tab("accounts");
  await c.type("GitHub token", "ghp_one");
  await whileSaving(c, () => c.type("GitHub token", "ghp_two"));
  assert.deepEqual([token, c.input("GitHub token").value, c.unsaved()], ["ghp_one", "ghp_two", true]);
  await c.click("Save");
  assert.deepEqual([token, c.unsaved()], ["ghp_two", false]);
});

test("a change another tab saved too is over: it doesn't come back when that tab saves something else", async () => {
  const c = await tab();
  await c.type("SSH host", "studio");
  server.ssh_host = "studio";
  await agentUpdated();
  assert.equal(c.unsaved(), false);
  server.ssh_host = "attic";
  await agentUpdated();
  assert.deepEqual([c.input("SSH host").value, c.unsaved()], ["attic", false]);
});

test("an emptied number is a change, though nothing is saved for it, and is refused", async () => {
  api.diskWrites = async () => ({ since: new Date().toISOString(), day: { total: 0, loft: 0, agents: 0, top: [], loft_ci: [], unattributed: 0 }, days: [], line_gb: 250, default_line_gb: 250, wear: null });
  const c = await tab("mac");
  await c.click("Automatic cleanup settings");
  const label = "Warn when the disk writes of a day pass (GB)";
  await c.type(label, "");
  assert.deepEqual([c.input(label).value, c.unsaved()], ["", true]);
  await c.click("Save");
  assert.deepEqual(sent, []);
  assert.match(c.div.textContent!, /must be a whole number of GB/);
});

test("turning auto-update off drops a branch typed under it", async () => {
  const c = await tab("updates");
  const auto = () => act(async () => c.div.querySelector<HTMLElement>("#updates [role=switch]")!.click());
  await c.type("Update from", "develop");
  await auto();
  await auto();
  assert.deepEqual([c.input("Update from").value, c.unsaved()], ["", false]);
});

test("a refused limit goes back to the one saved last, not the one the page opened with", async () => {
  const c = await tab();
  await c.limit("100");
  await c.limit("0");
  assert.equal(c.input("Agent limit").value, "100");
});
