// Settings › Heavy jobs (#1343), in jsdom with `api` stubbed: this Mac and how many jobs it runs at once, the jobs that
// run, wait and ended, Cancel, the page following the server, and its place in Settings only on a Mac.
import { after, afterEach, before, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h } from "react";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/settings/heavy", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "MouseEvent", "KeyboardEvent", "CustomEvent", "localStorage", "requestAnimationFrame", "cancelAnimationFrame"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });
Object.assign(globalThis, { EventSource: class { addEventListener() {} removeEventListener() {} close() {} }, ResizeObserver: class { observe() {} disconnect() {} }, IntersectionObserver: class { observe() {} disconnect() {} } });
let info: object = { platform: "macos", features: ["heavy_jobs"] };
globalThis.fetch = (async () => new Response(JSON.stringify(info), { status: 200 })) as typeof fetch;

let vite: ViteDevServer;
let api: any;
let createRoot: typeof import("react-dom/client").createRoot;
/** The server's heavy jobs. */
let line: any;
const settings = () => ({ settings: { projects_dir: "~/dev", claude_bin: "claude", ssh_host: "", auto_update: true, heavy_jobs: line.at_once }, github_token_set: false, restart_fields: [], pending_restart: [], running_agents: 0 });
const SVG = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><circle cx="50" cy="50" r="40" fill="#ff8a5c"/></svg>';
before(async () => {
  ({ createRoot } = await import("react-dom/client"));
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
  ({ api } = await vite.ssrLoadModule("/src/lib/api.ts"));
  for (const k of Object.keys(api)) if (typeof api[k] === "function" && k !== "info") api[k] = () => new Promise(() => {});
  api.org = async () => ({ on: false });
  api.settings = async () => settings();
  api.agents = async () => [{ id: "kiln", name: "Kiln Dev", role: "", avatar: { svg: SVG } }];
});
after(() => vite.close());
const mounted: (() => unknown)[] = [];
afterEach(async () => {
  for (const unmount of mounted.splice(0)) await unmount();
});

const ago = (min: number) => new Date(Date.now() - min * 60_000 - 5000).toISOString();
const job = (id: string, agent_name: string, command: string, more: object) => ({ id, agent_id: agent_name.split(" ")[0].toLowerCase(), agent_name, group: "films", command, mac: "Studio", asked_at: ago(200), started_at: null, ended_at: null, exit_code: null, why: null, ...more });
const RUNS = job("r1", "Kiln Dev", "blender -b shot_04.blend -a", { state: "running", started_at: ago(41) });
const WAITS = [
  job("w1", "Fern", "blender -b shot_05.blend -a", { state: "waiting", asked_at: ago(3) }),
  job("w2", "Kiln Dev", "godot --headless --path game", { state: "waiting", asked_at: ago(9) }),
];
const ended = (id: string, min: number, more: object) => job(id, "Moss", `ffmpeg -i ${id}.mov`, { started_at: ago(100 + min), ended_at: ago(100), ...more });
const ENDED = [
  ended("ok", 72, { state: "finished", exit_code: 0 }),
  ended("bad", 4, { state: "finished", exit_code: 3 }),
  ended("off", 18, { state: "cancelled" }),
  ended("cut", 9, { state: "interrupted" }),
  ended("never", 1, { state: "cancelled", started_at: null }),
];
const queue = (more: object = {}) => ({ mac: "Studio", at_once: 2, running: [], waiting: [], finished: [], ...more });

const flush = () => act(async () => new Promise((r) => setTimeout(r, 15)));
async function render(at = "/settings/heavy") {
  const { MemoryRouter, Routes, Route } = await vite.ssrLoadModule("/test/withRouter.ts");
  const { default: SettingsPage } = await vite.ssrLoadModule("/src/pages/Settings.tsx");
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  mounted.push(() => act(() => root.unmount()));
  await act(async () => root.render(h(MemoryRouter, { initialEntries: [at] }, h(Routes, null, h(Route, { path: "/settings/:page", element: h(SettingsPage) })))));
  await flush();
  const macs = () => div.querySelector<HTMLElement>("#heavy-macs")!;
  const jobs = () => div.querySelector<HTMLElement>("#heavy-jobs")!;
  const input = () => macs().querySelector<HTMLInputElement>("input")!;
  const type = (v: string) =>
    act(async () => {
      Object.getOwnPropertyDescriptor(dom.window.HTMLInputElement.prototype, "value")!.set!.call(input(), v);
      input().dispatchEvent(new dom.window.Event("input", { bubbles: true }));
    });
  const enter = async () => {
    await act(async () => void input().dispatchEvent(new dom.window.KeyboardEvent("keydown", { key: "Enter", bubbles: true })));
    await flush();
  };
  const leave = async () => {
    await act(async () => void input().dispatchEvent(new dom.window.FocusEvent("focusout", { bubbles: true })));
    await flush();
  };
  const heads = () => [...jobs().querySelectorAll(".eyebrow")].map((e) => e.textContent);
  /** Each row: its lead, agent, command, chips and time. */
  const rows = () =>
    [...jobs().querySelectorAll("li")].map((li) => {
      const [name, command] = [...li.querySelector(".flex-1")!.children];
      return [li.firstElementChild!.textContent, name.firstChild!.textContent, command.textContent, [...li.querySelectorAll(".chip")].map((c) => c.textContent).join(", "), li.querySelector(".min-w-16")!.textContent];
    });
  const cancel = (who: string, n = 0) => [...jobs().querySelectorAll<HTMLButtonElement>(`button[aria-label="Cancel ${who}'s heavy job"]`)][n];
  return { div, macs, jobs, input, type, enter, leave, heads, rows, cancel };
}
/** The server says the heavy jobs changed. */
const moved = async () => {
  const { announce } = await vite.ssrLoadModule("/src/lib/events.ts");
  await act(async () => announce({ type: "heavy_jobs" }));
  await flush();
};
const dialog = () => document.querySelector<HTMLElement>("[role=dialog]");
const press = async (el: HTMLElement) => {
  await act(async () => el.click());
  await flush();
};
const inDialog = (name: string) => [...dialog()!.querySelectorAll("button")].find((b) => b.textContent === name)!;

function serve(q: any) {
  line = q;
  const sent: any[] = [];
  api.heavyJobs = async () => ({ ...line });
  api.saveHeavyJobs = async (n: number) => {
    sent.push(n);
    line = { ...line, at_once: n };
    return settings();
  };
  return sent;
}

test("this Mac shows how many jobs run and how many at once, and Enter or leaving the field saves a new number by itself", async () => {
  const sent = serve(queue({ running: [RUNS] }));
  const c = await render();
  assert.match(c.macs().textContent!, /StudioThis Mac1 running/);
  assert.equal(c.input().getAttribute("aria-label"), "Heavy jobs at once on Studio");
  assert.equal(c.input().value, "2");
  await c.type("3");
  assert.deepEqual(sent, [], "nothing sent while typing");
  await c.enter();
  await c.leave();
  assert.deepEqual([sent, c.input().value], [[3], "3"]);
  await c.type("4");
  await c.leave();
  assert.deepEqual([sent, c.input().value], [[3, 4], "4"]);
  assert.doesNotMatch(c.div.textContent!, /Unsaved changes/);
  // Changed in another tab, it follows.
  line = queue({ at_once: 6 });
  await moved();
  assert.equal(c.input().value, "6");
  assert.match(c.macs().textContent!, /Nothing running/);
});

test("a number that isn't a whole one from 1 to 16 says why, and the saved one comes back", async () => {
  const sent = serve(queue());
  const c = await render();
  const why = () => c.macs().querySelector("[role=alert]")?.textContent;
  for (const bad of ["0", "17", "1.5", ""]) {
    await c.type(bad);
    assert.equal(why(), undefined, "typing clears it");
    await c.enter();
    assert.equal(why(), "Jobs at once must be a whole number from 1 to 16", bad);
    assert.equal(c.input().value, "2", bad);
  }
  assert.deepEqual(sent, []);
  await c.type("16");
  await c.enter();
  assert.deepEqual([sent, why()], [[16], undefined]);
});

test("saving another setting never sends the number of heavy jobs", async () => {
  serve(queue());
  const c = await render("/settings/general");
  const saved: any[] = [];
  api.saveSettings = async (s: any) => (saved.push(JSON.parse(JSON.stringify(s))), settings());
  await press(c.div.querySelector<HTMLElement>("#agents [role=switch]")!);
  await press([...c.div.querySelectorAll("button")].find((b) => b.textContent === "Save")!);
  assert.equal(saved.length, 1);
  assert.equal("heavy_jobs" in saved[0], false);
});

test("the jobs that run, wait in their order and ended show their agent, command, Mac, time and result", async () => {
  serve(queue({ running: [RUNS], waiting: WAITS, finished: ENDED }));
  const c = await render();
  assert.deepEqual(c.heads(), ["Running · 1", "Waiting · 2", "Finished"]);
  assert.deepEqual(c.rows(), [
    ["Running", "Kiln Dev", "blender -b shot_04.blend -a", "Studio", "41m"],
    ["Place 1", "Fern", "blender -b shot_05.blend -a", "Any Mac", "waited 3m"],
    ["Place 2", "Kiln Dev", "godot --headless --path game", "Any Mac", "waited 9m"],
    ["", "Moss", "ffmpeg -i ok.mov", "Studio, Done", "1h 12m"],
    ["", "Moss", "ffmpeg -i bad.mov", "Studio, Failed", "4m"],
    ["", "Moss", "ffmpeg -i off.mov", "Studio, Cancelled", "18m"],
    ["", "Moss", "ffmpeg -i cut.mov", "Studio, Interrupted", "9m"],
    ["", "Moss", "ffmpeg -i never.mov", "Cancelled", ""],
  ]);
  const tones = [...c.jobs().querySelectorAll("li .chip:last-of-type")].slice(-5).map((e) => e.className.match(/text-(good|bad|warn|fg-2)/)![1]);
  assert.deepEqual(tones, ["good", "bad", "fg-2", "warn", "fg-2"]);
  assert.equal(c.jobs().querySelector("[title^=blender]")!.getAttribute("title"), RUNS.command, "the whole command as its title");
  // An agent Loft still has opens from its sticker; one deleted keeps its name.
  assert.deepEqual([...c.jobs().querySelectorAll("li a")].map((a) => a.getAttribute("href")), ["/agents/kiln", "/agents/kiln"]);
  // On a phone the Mac and the time are beside the name.
  assert.equal(c.jobs().querySelector("li .sm\\:hidden")!.textContent, " · Studio · 41m");
  // Only the latest 10 that ended.
  line = queue({ finished: Array.from({ length: 12 }, (_, i) => ended(`n${i}`, 2, { state: "finished", exit_code: 0 })) });
  await moved();
  assert.deepEqual(c.rows().map((r) => r[2]), Array.from({ length: 10 }, (_, i) => `ffmpeg -i n${i}.mov`));
  assert.deepEqual(c.heads(), ["Finished"], "a heading with no rows isn't shown");
});

test("the page follows the server while open: one ends and the next starts", async () => {
  serve(queue({ running: [RUNS], waiting: WAITS }));
  const c = await render();
  line = queue({ running: [{ ...WAITS[0], state: "running", started_at: ago(0) }], waiting: [WAITS[1]], finished: [{ ...RUNS, state: "finished", exit_code: 0, ended_at: ago(0) }] });
  await moved();
  assert.deepEqual(c.rows().map((r) => [r[0], r[1], r[3]]), [["Running", "Fern", "Studio"], ["Place 1", "Kiln Dev", "Any Mac"], ["", "Kiln Dev", "Studio, Done"]]);
});

test("Cancel takes a waiting job out at once, and asks first for one that runs", async () => {
  serve(queue({ running: [RUNS], waiting: WAITS }));
  const c = await render();
  const sent: string[] = [];
  let answer = () => {};
  api.cancelHeavyJob = (id: string) => {
    sent.push(id);
    return new Promise((r) => (answer = () => ((line = { ...line, running: line.running.filter((j: any) => j.id !== id), waiting: line.waiting.filter((j: any) => j.id !== id) }), r({ ok: true }))));
  };
  await press(c.cancel("Fern"));
  assert.equal(dialog(), null, "a waiting one doesn't ask");
  assert.deepEqual([sent, c.cancel("Fern").disabled, c.cancel("Fern").classList.contains("animate-breathe")], [["w1"], true, true]);
  await act(async () => answer());
  await flush();
  assert.deepEqual(c.heads(), ["Running · 1", "Waiting · 1"]);

  await press(c.cancel("Kiln Dev"));
  assert.match(dialog()!.textContent!, /^Cancel this heavy job\?Kiln Dev's job has run for 41m on Studio\. It stops now, and its work so far is lost\.blender -b shot_04\.blend -a/);
  await press(inDialog("Keep running"));
  assert.equal(dialog(), null);
  assert.deepEqual(sent, ["w1"], "it goes on");
  await press(c.cancel("Kiln Dev"));
  await press(inDialog("Cancel job"));
  assert.deepEqual([sent, inDialog("Cancel job").disabled, inDialog("Cancel job").classList.contains("animate-breathe")], [["w1", "r1"], true, true]);
  await act(async () => answer());
  await flush();
  assert.equal(dialog(), null);
  assert.deepEqual(c.heads(), ["Waiting · 1"]);
});

test("a Cancel that fails says why in the card and changes nothing", async () => {
  serve(queue({ running: [RUNS] }));
  const c = await render();
  api.cancelHeavyJob = async () => Promise.reject(new Error("Loft is restarting"));
  await press(c.cancel("Kiln Dev"));
  await press(inDialog("Cancel job"));
  assert.equal(dialog(), null);
  assert.equal(c.jobs().querySelector("[role=alert]")!.textContent, "Couldn't cancel Kiln Dev's heavy job: Loft is restarting");
  assert.deepEqual([c.heads(), c.cancel("Kiln Dev").disabled], [["Running · 1"], false]);
});

test("with no job it says what a heavy job is; loading, both cards have skeletons; a failed read says why with Try again", async () => {
  serve(queue());
  let c = await render();
  assert.match(c.jobs().textContent!, /No heavy job yet\. A heavy job is a long command an agent gives to Loft, such as a render or a game test\./);
  api.heavyJobs = () => new Promise(() => {});
  c = await render();
  assert.deepEqual([c.macs(), c.jobs()].map((e) => e.querySelectorAll(".skeleton").length), [2, 2]);
  api.heavyJobs = async () => Promise.reject(new Error("the server didn't answer"));
  c = await render();
  assert.match(c.jobs().textContent!, /Couldn't read the heavy jobs: the server didn't answer/);
  assert.equal(c.div.querySelectorAll(".skeleton").length, 0, "nothing still loads");
  serve(queue());
  await press([...c.jobs().querySelectorAll("button")].find((b) => b.textContent === "Try again")!);
  assert.match(c.jobs().textContent!, /No heavy job yet/);
});

test("Heavy jobs is right after This Mac, and off a Mac it isn't listed and its address opens General", async () => {
  const { reloadInfo } = await vite.ssrLoadModule("/src/hooks/useOffered.ts");
  serve(queue());
  const pages = (div: Element) => [...div.querySelectorAll("nav[aria-label=Settings] a[href^='/settings/']")].map((a) => a.textContent);
  let c = await render();
  assert.deepEqual(pages(c.div).slice(3, 6), ["This Mac", "Heavy jobs", "Other devices"]);
  assert.equal(c.div.querySelector("#settings-page")!.nextElementSibling!.textContent, "Long commands your agents give to Loft, such as a render or a game test, and the Macs that run them.");
  for (const platform of ["linux", "windows"]) {
    info = { platform, features: ["tasks"] };
    await act(async () => void (await reloadInfo()));
    c = await render();
    assert.ok(!pages(c.div).includes("Heavy jobs"), platform);
    assert.equal(c.div.querySelector("#settings-page")!.textContent, "General", platform);
  }
  info = { platform: "macos", features: ["heavy_jobs"] };
  await act(async () => void (await reloadInfo()));
});
