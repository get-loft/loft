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
const job = (id: string, agent_name: string, command: string, more: object) => ({ id, agent_id: agent_name.split(" ")[0].toLowerCase(), agent_name, group: "films", command, mac: "Studio", only: null, helper: null, asked_at: ago(200.5), started_at: null, ended_at: null, exit_code: null, why: null, ...more });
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
const REMOVE_LINE = "~/.local/share/loft-helper/loft helper remove";
const queue = (more: object = {}) => ({ mac: "Studio", at_once: 2, running: [], waiting: [], finished: [], helpers: [], asks: [], remove_line: REMOVE_LINE, ...more });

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
  /** Each row: its lead, agent, command, chips and times. */
  const rows = () =>
    [...jobs().querySelectorAll("li")].map((li) => {
      const [name, command] = [...li.querySelector(".flex-1")!.children];
      return [li.firstElementChild!.textContent, name.firstChild!.textContent, command.textContent, [...li.querySelectorAll(".chip")].map((c) => c.textContent).join(", "), timesOf(li)];
    });
  const cancel = (who: string, n = 0) => [...jobs().querySelectorAll<HTMLButtonElement>(`button[aria-label="Cancel ${who}'s heavy job"]`)][n];
  return { div, macs, jobs, input, type, enter, leave, heads, rows, cancel };
}
/** A row's times, as "waited 3m · ran 4m". */
const timesOf = (li: Element) => [...li.querySelectorAll(".inline-block")].map((t) => t.textContent).join(" ").replaceAll("\u00a0", " ");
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
const inDialog = (name: string) => [...dialog()!.querySelectorAll("button")].find((b) => b.textContent!.trim() === name)!;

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
  assert.match(c.macs().textContent!, /StudioThis Mac1 runningKiln Dev · blender -b shot_04\.blend -a/);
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

test("the jobs that run, wait in their order and ended show their agent, command, Mac, times and result", async () => {
  serve(queue({ running: [RUNS], waiting: WAITS, finished: ENDED }));
  const c = await render();
  assert.deepEqual(c.heads(), ["Running · 1", "Waiting · 2", "Finished"]);
  assert.deepEqual(c.rows(), [
    ["Running", "Kiln Dev", "blender -b shot_04.blend -a", "Studio", "waited 2h 39m · running 41m"],
    ["Place 1", "Fern", "blender -b shot_05.blend -a", "Any Mac", "waited 3m"],
    ["Place 2", "Kiln Dev", "godot --headless --path game", "Any Mac", "waited 9m"],
    ["", "Moss", "ffmpeg -i ok.mov", "Studio, Done", "waited 28m · ran 1h 12m"],
    ["", "Moss", "ffmpeg -i bad.mov", "Studio, Failed", "waited 1h 36m · ran 4m"],
    ["", "Moss", "ffmpeg -i off.mov", "Studio, Cancelled", "waited 1h 22m · ran 18m"],
    ["", "Moss", "ffmpeg -i cut.mov", "Studio, Interrupted", "waited 1h 31m · ran 9m"],
    ["", "Moss", "ffmpeg -i never.mov", "Cancelled", "waited 1h 40m"],
  ]);
  const tones = [...c.jobs().querySelectorAll("li .chip:last-of-type")].slice(-5).map((e) => e.className.match(/text-(good|bad|warn|fg-2)/)![1]);
  assert.deepEqual(tones, ["good", "bad", "fg-2", "warn", "fg-2"]);
  assert.equal(c.jobs().querySelector("[title^=blender]")!.getAttribute("title"), RUNS.command, "the whole command as its title");
  // An agent Loft still has opens from its sticker; one deleted keeps its name.
  assert.deepEqual([...c.jobs().querySelectorAll("li a")].map((a) => a.getAttribute("href")), ["/agents/kiln", "/agents/kiln"]);
  // On a phone the Mac is there too, and the times have a line of their own, each in one piece with the dot after it.
  assert.equal(c.jobs().querySelector("li .sm\\:hidden")!.textContent, " ·\u00a0Studio");
  assert.equal(c.jobs().querySelector("li .flex-1 > div")!.textContent!.trimEnd(), "Kiln Dev ·\u00a0Studio · waited 2h 39m\u00a0· running 41m");
  const times = c.jobs().querySelector("li .max-sm\\:block")!;
  assert.equal(times.firstElementChild!.className, "max-sm:hidden", "the dot after the name");
  assert.deepEqual([...times.querySelectorAll(".inline-block")].map((t) => t.textContent), ["waited 2h 39m\u00a0·", "running 41m"]);
  // Only the latest 10 that ended.
  line = queue({ finished: Array.from({ length: 12 }, (_, i) => ended(`n${i}`, 2, { state: "finished", exit_code: 0 })) });
  await moved();
  assert.deepEqual(c.rows().map((r) => r[2]), Array.from({ length: 10 }, (_, i) => `ffmpeg -i n${i}.mov`));
  assert.deepEqual(c.heads(), ["Finished"], "a heading with no rows isn't shown");
});

test("a job says how long it waited, its helper computer got ready and its command ran, and no part it didn't have", async () => {
  const { jobTimes } = await vite.ssrLoadModule("/src/lib/heavyJobs.ts");
  const T = Date.parse("2026-12-31T12:00:00Z");
  const at = (secs: number) => new Date(T + secs * 1000).toISOString();
  // Asked for at 0; `now` is 20 minutes later.
  const times = (more: object) => jobTimes({ ...job("j", "Moss", "x", {}), asked_at: at(0), ...more }, T + 1200_000).join(" · ");
  const there = { helper: "m1", started_at: at(180) };
  const here = { started_at: at(180), ran_at: null };
  const done = { state: "finished", exit_code: 0, ended_at: at(1080) };

  assert.equal(times({ ...there, ...done, ran_at: at(480) }), "waited 3m · got ready 5m · ran 10m");
  assert.equal(times({ ...there, state: "running", ran_at: null }), "waited 3m · getting ready 17m");
  assert.equal(times({ ...there, state: "running", ran_at: at(480) }), "waited 3m · got ready 5m · running 12m");
  assert.equal(times({ ...here, ...done }), "waited 3m · ran 15m", "the main Mac has nothing to get ready");
  assert.equal(times({ ...here, state: "running" }), "waited 3m · running 17m");
  assert.equal(times({ ...here, ...done, started_at: at(0.4) }), "ran 17m", "one that waited no time");
  assert.equal(times({ ...there, ...done, started_at: at(0.4), ran_at: at(0.9) }), "ran 17m", "nor took any to get ready");
  assert.equal(times({ state: "waiting" }), "waited 20m");
  assert.equal(times({ ...there, ...done, state: "cancelled", ran_at: null }), "waited 3m · got ready 15m", "one that ended before its command started");
  assert.equal(times({ ...there, ...done, exit_code: 1, ran_at: null, ended_at: at(180.4) }), "waited 3m", "one turned down there at once");
  assert.equal(times({ state: "cancelled", ended_at: at(240) }), "waited 4m", "one that never started");
  // Saved before Loft kept when a command starts there.
  assert.equal(times({ ...there, ...done }), "waited 3m · took 15m");
  assert.equal(times({ started_at: at(180), ...done }), "waited 3m · ran 15m");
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

  line = queue({ running: [{ ...RUNS, mac: "Attic MacBook", helper: "m1", ran_at: null }] });
  await moved();
  await press(c.cancel("Kiln Dev"));
  assert.match(dialog()!.textContent!, /Kiln Dev's job has been getting ready for 41m on Attic MacBook\. It stops now/);
});

test("a quick command is marked while it runs and among the finished, takes no place on its computer, and can be cancelled", async () => {
  const film = job("r1", "Kiln Dev", "blender -b shot_04.blend -a", { state: "running", started_at: ago(41), helper: "h1", mac: "Attic", ran_at: ago(40) });
  const quick = job("q1", "Fern", "df -h", { state: "running", started_at: ago(0), helper: "h1", mac: "Attic", only: "Attic", ran_at: ago(0), quick: true });
  const cancelled: string[] = [];
  api.cancelHeavyJob = async (id: string) => void cancelled.push(id);
  serve(queue({ running: [film, quick], finished: [ended("old", 0, { state: "finished", exit_code: 0, quick: true })], helpers: [helper("h1", "Attic", { running: 1 })] }));
  const c = await render();
  assert.deepEqual(c.rows().map(([, name, command, chips]) => [name, command, chips]), [
    ["Kiln Dev", "blender -b shot_04.blend -a", "Attic"],
    ["Fern", "df -h", "Quick, Attic"],
    ["Moss", "ffmpeg -i old.mov", "Quick, Studio, Done"],
  ]);
  const attic = c.macs().querySelectorAll("li")[1].textContent!;
  assert.ok(attic.includes("1 running") && attic.includes("shot_04") && !attic.includes("df -h"), attic);

  await press(c.jobs().querySelector<HTMLButtonElement>(`button[aria-label="Cancel Fern's quick command"]`)!);
  assert.ok(dialog()!.textContent!.startsWith("Cancel this quick command?Fern's command has run for "), dialog()!.textContent!);
  await press(inDialog("Cancel command"));
  assert.deepEqual(cancelled, ["q1"]);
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

test("each job shows the Mac it runs on or asked for, and each Mac counts its own", async () => {
  const there = { ...RUNS, id: "r2", agent_name: "Fern", mac: "Attic MacBook", helper: "m1" };
  serve(queue({ running: [RUNS, there], waiting: [{ ...WAITS[0], only: "Attic MacBook" }, WAITS[1], { ...WAITS[1], id: "w3", any: true }], finished: [{ ...ENDED[0], mac: "Attic MacBook", helper: "m1" }], helpers: [helper("m1", "Attic MacBook", { running: 1 })] }));
  const c = await render();
  assert.deepEqual(c.rows().map((r) => r[3]), ["Studio", "Attic MacBook", "Only Attic MacBook", "Any Mac", "Any computer", "Attic MacBook, Done"]);
  assert.match(c.macs().textContent!, /StudioThis Mac1 runningKiln Dev · blender -b shot_04\.blend -a.*Attic MacBookMacOnline1 runningFern · blender -b shot_04\.blend -a/);
});

const helper = (id: string, name: string, more: object = {}) => ({ id, name, system: "mac", state: "online", paused: false, at_once: 1, running: 0, update_error: null, last_seen_at: ago(0), ...more });
const asks = (more: object = {}) => ({ id: "a1", name: "Attic MacBook", system: "mac", state: "waiting", code: "482 913", expires_in: 102, ...more });
const LINE = "curl -fsSL https://studio.tail1234.ts.net/helper/install | sh";
const WINDOWS_LINE = "irm https://studio.tail1234.ts.net/helper/windows | iex";
const add = (c: { macs: () => HTMLElement }) => press([...c.macs().querySelectorAll("button")].find((b) => b.textContent === "+ Add a computer")!);

test("each Helper Mac shows its name, its state in a word, and its own number at once, saved by itself", async () => {
  serve(queue({ helpers: [helper("m1", "Attic MacBook", { running: 1 }), helper("m2", "Old Mini", { state: "offline", last_seen_at: ago(180), at_once: 3 }), helper("m3", "Travel Air", { state: "updating" }), helper("m4", "Full Mini", { state: "updating", update_error: "couldn't save it: No space left on device (os error 28)" }), helper("m5", "New PC", { system: "windows", state: "joining", last_seen_at: null }), helper("m6", "Lost PC", { system: "windows", state: "offline", last_seen_at: null })] }));
  const c = await render();
  const rows = () => [...c.macs().querySelectorAll("li")];
  assert.deepEqual(rows().map((r) => [r.querySelector(".font-medium > span")!.textContent, [...r.querySelectorAll(".chip")].map((x) => x.textContent).join(""), r.querySelector(".text-fg-3")!.textContent, r.querySelector("input")!.value]), [
    ["Studio", "This Mac", "Nothing running", "2"],
    ["Attic MacBook", "MacOnline", "1 running", "1"],
    ["Old Mini", "MacOffline", "Last seen 3h ago", "3"],
    ["Travel Air", "MacUpdating", "Gets jobs once it has this Loft's version", "1"],
    ["Full Mini", "MacUpdating", "Couldn't update: couldn't save it: No space left on device (os error 28). Tries again in a few minutes", "1"],
    ["New PC", "WindowsJoining", "Gets jobs once its helper connects", "1"],
    ["Lost PC", "WindowsOffline", "Never connected", "1"],
  ]);
  assert.deepEqual(rows().slice(1).map((r) => r.querySelector(".chip:last-of-type")!.className.match(/text-(good|warn|fg-2)/)![1]), ["good", "warn", "fg-2", "fg-2", "fg-2", "warn"]);
  const sent: any[] = [];
  api.saveHelper = async (id: string, n: number) => (sent.push([id, n]), { ok: true });
  const field = rows()[2].querySelector("input")!;
  assert.equal(field.getAttribute("aria-label"), "Heavy jobs at once on Old Mini");
  await act(async () => {
    Object.getOwnPropertyDescriptor(dom.window.HTMLInputElement.prototype, "value")!.set!.call(field, "5");
    field.dispatchEvent(new dom.window.Event("input", { bubbles: true }));
  });
  await act(async () => void field.dispatchEvent(new dom.window.KeyboardEvent("keydown", { key: "Enter", bubbles: true })));
  await flush();
  assert.deepEqual(sent, [["m2", 5]]);
});

test("Add a computer shows the line, then the code of the Mac that asks, and Allow adds it with a toast", async () => {
  serve(queue());
  api.helperLine = async () => ({ line: LINE, windows: WINDOWS_LINE });
  const c = await render();
  const { Toaster } = await vite.ssrLoadModule("/src/components/FloatingBar.tsx");
  const root = createRoot(document.body.appendChild(document.createElement("div")));
  mounted.push(() => act(() => root.unmount()));
  await act(async () => root.render(h(Toaster)));
  await add(c);
  assert.match(dialog()!.textContent!, /^Add a computerWhich kind of computer is it\?MacWindowsLinuxAnother Mac of yours, with the same kind of processor as this one\. It needs Tailscale, signed in to your account\.On that Mac, open Terminal/);
  assert.equal(dialog()!.querySelector("pre")!.textContent, LINE);
  assert.ok(dialog()!.querySelector("[aria-label='Copy code']"));
  assert.match(dialog()!.textContent!, /Waiting for that Mac…/);

  line = { ...line, asks: [asks()] };
  await moved();
  assert.match(dialog()!.textContent!, /^Attic MacBook asks to be a Helper MacCheck that the Terminal on that Mac shows this code\. Allow only if it is the same\.482 913Macexpires in 1m 4[12]sHeavy jobs run there as you, with your full access on that Mac\.DenyAllow$/);
  // Another Mac that asks meanwhile doesn't take its place.
  line = { ...line, asks: [asks({ id: "a0", name: "Stranger", code: "111 111" }), asks()] };
  await moved();
  assert.match(dialog()!.textContent!, /^Attic MacBook asks/);

  const sent: any[] = [];
  api.answerHelper = async () => Promise.reject(new Error("Loft is restarting"));
  await press(inDialog("Allow"));
  assert.equal(dialog()!.querySelector("[role=alert]")!.textContent, "Loft is restarting", "a failed one says why and stays");
  api.answerHelper = async (id: string, allow: boolean) => {
    sent.push([id, allow]);
    line = { ...line, helpers: [helper("a1", "Attic MacBook")], asks: [asks({ state: "allowed", code: null, expires_in: null })] };
    return { ok: true };
  };
  await press(inDialog("Allow"));
  assert.deepEqual(sent, [["a1", true]]);
  assert.equal(dialog(), null);
  assert.match(document.body.textContent!, /Attic MacBook is now a Helper Mac\./);
  assert.match(c.macs().textContent!, /Attic MacBookMacOnlineNothing running/);
});

test("Add asks which kind of computer it is and shows that kind's line", async () => {
  serve(queue());
  api.helperLine = async () => ({ line: LINE, windows: WINDOWS_LINE });
  const c = await render();
  await add(c);
  const group = dialog()!.querySelector("[role=group]")!;
  assert.equal(document.getElementById(group.getAttribute("aria-labelledby")!)!.textContent, "Which kind of computer is it?");
  const shown = () => [group.querySelector("[aria-pressed=true]")!.textContent, dialog()!.querySelector("pre")!.textContent, dialog()!.querySelector("[role=status]")!.textContent];
  assert.deepEqual(shown(), ["Mac", LINE, "Waiting for that Mac…"]);
  await press(inDialog("Windows"));
  assert.deepEqual(shown(), ["Windows", WINDOWS_LINE, "Waiting for that PC…"]);
  assert.match(dialog()!.textContent!, /On that PC, open PowerShell as yourself and paste this line:.*It downloads a Linux of Loft's own, about 400 MB, then shows a 6-digit code\./);
  await press(inDialog("Linux"));
  assert.deepEqual(shown(), ["Linux", LINE, "Waiting for that computer…"]);
  assert.match(dialog()!.textContent!, /On that computer, open a terminal as yourself, not as root, and paste this line:/);
});

test("a request to join shows the computer's kind beside its code, whichever kind was chosen, and what Allow gives", async () => {
  for (const [system, kind, says, then] of [
    ["linux", "Linux", "Check that the terminal on that computer shows this code.", "Heavy jobs run there as you, with your full access on that computer."],
    ["windows", "Windows", "Check that PowerShell on that PC shows this code.", "Heavy jobs run there in a Linux of Loft's own, apart from your Windows files."],
  ]) {
    serve(queue({ asks: [asks({ name: "tower", system })] }));
    const c = await render();
    await add(c);
    const text = dialog()!.textContent!;
    assert.ok(text.startsWith(`tower asks to be a helper computer${says} Allow only if it is the same.482 913${kind}expires in`), text);
    assert.ok(text.includes(then), text);
    await mounted.pop()!();
  }
});

test("Deny, or an answer in Needs you, closes the dialog; a code that expired goes back to the line and says so", async () => {
  serve(queue({ asks: [asks()] }));
  api.helperLine = async () => ({ line: LINE, windows: WINDOWS_LINE });
  const c = await render();
  const ends = (state: string) => (line = { ...line, asks: [asks({ state, code: null, expires_in: null })] });
  await add(c);
  api.answerHelper = async () => (ends("denied"), { ok: true });
  await press(inDialog("Deny"));
  assert.equal(dialog(), null);
  // Reopened, a request that ended before isn't told about.
  ends("expired");
  await moved();
  await add(c);
  assert.doesNotMatch(dialog()!.textContent!, /expired/);
  line = queue({ asks: [asks({ id: "a2" })] });
  await moved();
  assert.match(dialog()!.textContent!, /482 913/);
  line = queue({ asks: [asks({ id: "a2", state: "expired", code: null, expires_in: null })] });
  await moved();
  assert.equal(dialog()!.querySelector("[role=alert]")!.textContent, "Attic MacBook's code expired before you answered. Run the line there again for a new one.");
  assert.match(dialog()!.textContent!, /^Add a computer.*Waiting for that Mac…/);
  // It asks again, and is allowed in Needs you.
  line = queue({ asks: [asks({ id: "a3" })] });
  await moved();
  line = queue({ helpers: [helper("a3", "Attic MacBook")], asks: [asks({ id: "a3", state: "allowed", code: null, expires_in: null })] });
  await moved();
  assert.equal(dialog(), null);
});

test("Pause and Resume act at once in every state, the button breathes meanwhile, and one that fails says why", async () => {
  serve(queue({ helpers: [helper("m1", "Attic MacBook", { running: 1 }), helper("m2", "Old Mini", { state: "offline", last_seen_at: ago(180) }), helper("m3", "Travel Air", { state: "updating" })] }));
  const c = await render();
  const rows = () => [...c.macs().querySelectorAll("li")];
  const button = (name: string) => c.macs().querySelector<HTMLButtonElement>(`button[aria-label="${name}"]`)!;
  assert.deepEqual(rows().map((r) => [...r.querySelectorAll("button")].map((b) => b.getAttribute("aria-label"))), [
    [],
    ["Pause Attic MacBook", "Remove Attic MacBook"],
    ["Pause Old Mini", "Remove Old Mini"],
    ["Pause Travel Air", "Remove Travel Air"],
  ]);
  const sent: any[] = [];
  let answer = () => {};
  api.pauseHelper = (id: string, paused: boolean) => {
    sent.push([id, paused]);
    return new Promise((r) => (answer = () => ((line = { ...line, helpers: line.helpers.map((m: any) => (m.id === id ? { ...m, paused } : m)) }), r({ ok: true }))));
  };
  await press(button("Pause Attic MacBook"));
  assert.equal(dialog(), null, "no dialog");
  const waits = button("Pause Attic MacBook");
  await press(waits);
  assert.deepEqual([sent, waits.getAttribute("aria-busy"), waits.disabled, waits.classList.contains("animate-breathe")], [[["m1", true]], "true", false, true], "sent once, and it keeps the focus");
  await act(async () => answer());
  await flush();
  const said = (n: number) => [rows()[n].querySelector(".chip:last-of-type")!.textContent, rows()[n].querySelector(".text-fg-3")!.textContent];
  assert.deepEqual(said(1), ["Paused", "Finishing 1 job, then gets no more until you resume it"]);
  assert.match(rows()[1].querySelector(".chip:last-of-type")!.className, /text-fg-2/);
  line = { ...line, helpers: line.helpers.map((m: any) => ({ ...m, running: 0 })) };
  await moved();
  assert.deepEqual(said(1), ["Paused", "Gets no jobs until you resume it"]);
  await press(button("Pause Old Mini"));
  await act(async () => answer());
  await flush();
  assert.equal(said(2)[0], "Paused", "also one that is offline");

  api.pauseHelper = async () => Promise.reject(new Error("Loft is restarting"));
  await press(button("Resume Attic MacBook"));
  assert.equal(c.macs().querySelector("[role=alert]")!.textContent, "Couldn't resume Attic MacBook: Loft is restarting");
  assert.deepEqual([said(1)[0], button("Resume Attic MacBook").getAttribute("aria-busy")], ["Paused", "false"], "nothing changed");
  api.pauseHelper = async (id: string, paused: boolean) => (sent.push([id, paused]), (line = { ...line, helpers: line.helpers.map((m: any) => (m.id === id ? { ...m, paused } : m)) }), { ok: true });
  await press(button("Resume Attic MacBook"));
  assert.deepEqual([sent.at(-1), said(1)[0], c.macs().querySelector("[role=alert]")], [["m1", false], "Online", null]);
});

test("a job that waits for a paused Mac says so under its command", async () => {
  const waiting = [{ ...WAITS[0], only: "Attic MacBook", to: "m1" }, { ...WAITS[1], only: "Old Mini", to: "m2" }, { ...WAITS[1], id: "w3" }];
  serve(queue({ waiting, helpers: [helper("m1", "Attic MacBook", { paused: true }), helper("m2", "Old Mini", { state: "offline" })] }));
  const c = await render();
  const under = () => [...c.jobs().querySelectorAll("li")].map((li) => li.querySelector(".flex-1")!.children[2]?.textContent);
  assert.deepEqual(under(), ["Waits for Attic MacBook, which is paused", undefined, undefined]);
  line = { ...line, helpers: [helper("m1", "Attic MacBook")] };
  await moved();
  assert.deepEqual(under(), [undefined, undefined, undefined]);
});

test("a job waits for a paused computer by its id, not by its name", async () => {
  const { waitsForPaused } = await vite.ssrLoadModule("/src/lib/heavyJobs.ts");
  const two = [helper("m1", "Old Mini", { paused: true }), helper("m2", "Old Mini")];
  const on = (to: string, more: object = {}) => waitsForPaused({ ...WAITS[0], only: "Old Mini", to, ...more }, two);
  assert.deepEqual([on("m1"), on("m2"), on("here"), on("m1", { state: "running" })], [true, false, false, false]);
});

const place = (to: string, name: string, more: object = {}) => ({ to, name, room: false, asked: false, no: null, ...more });
/** Fern's job, which waits for any Mac, and where it can go. */
const MOVES = [place("here", "Studio"), place("m1", "Attic MacBook", { room: true }), place("m2", "tower", { room: true }), place("m3", "DEN"), place("m4", "Old Mini", { no: "The job was there before and couldn't run" }), place("any_mac", "any Mac", { asked: true })];
const HELPERS = [helper("m1", "Attic MacBook"), helper("m2", "tower", { system: "linux" }), helper("m3", "DEN", { system: "windows", state: "offline" }), helper("m4", "Old Mini", { paused: true })];
const FERN = { ...WAITS[0], to: "any_mac", moves: MOVES };
const menu = () => document.querySelector<HTMLElement>("[role=menu]");
const items = () => [...menu()!.querySelectorAll<HTMLElement>("[role=menuitemradio]")];
const item = (name: string) => items().find((i) => i.querySelector("span > span")!.textContent === name)!;
const mover = (c: { jobs: () => HTMLElement }, who = "Fern") => c.jobs().querySelector<HTMLElement>(`button[aria-label$="move ${who}'s heavy job"]`)!;
const inMenu = (k: string) => act(async () => void document.activeElement!.dispatchEvent(new dom.window.KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true })));
const focused = () => document.activeElement!.querySelector("span > span")?.textContent;
/** What the page sends, and the server takes. */
function takes() {
  const sent: any[] = [];
  api.moveHeavyJob = async (id: string, to: string) => {
    sent.push([id, to]);
    const m = MOVES.find((x) => x.to === to)!;
    line = { ...line, waiting: line.waiting.map((j: any) => (j.id === id ? { ...j, to, only: to === "any_mac" ? null : m.name } : j)) };
    return { ok: true };
  };
  return sent;
}

test("a waiting job's menu has each computer with its state, marks where it waits, and a choice moves it", async () => {
  serve(queue({ running: [RUNS], waiting: [FERN], helpers: HELPERS }));
  const sent = takes();
  const c = await render();
  assert.equal(c.jobs().querySelectorAll("[aria-haspopup=menu]").length, 1, "one that runs has none");
  await press(mover(c));
  assert.match(menu()!.textContent!, /^The job keeps its turn, and Fern is told\. Times and results may differ on another computer\. On one that lacks a program it needs, it fails\./);
  assert.deepEqual(items().map((i) => [...i.querySelectorAll("span > span")].map((s) => s.textContent)), [
    ["Studio", "This Mac · No room now"],
    ["Attic MacBook", "Mac · Has room now"],
    ["tower", "Linux · Has room now"],
    ["DEN", "Windows · Offline, the job waits for it"],
    ["Old Mini", "Mac · The job was there before and couldn't run"],
    ["Any Mac", "The first with room · Fern's choice"],
  ]);
  assert.deepEqual(items().filter((i) => i.getAttribute("aria-checked") === "true"), [item("Any Mac")]);
  assert.equal(item("Old Mini").getAttribute("aria-disabled"), "true");
  await press(item("Old Mini"));
  assert.ok(menu(), "one it can't go to isn't chosen");
  await press(item("Attic MacBook"));
  assert.deepEqual([sent, menu(), dialog(), mover(c).textContent], [[["w1", "m1"]], null, null, "Only Attic MacBook"]);
  await press(mover(c));
  await press(item("Attic MacBook"));
  assert.deepEqual([sent.length, menu()], [1, null], "where it waits already, nothing is sent");
});

test("the keyboard alone moves a job: the menu opens on where it waits, the arrows go round, Esc gives the focus back", async () => {
  serve(queue({ waiting: [FERN], helpers: HELPERS }));
  const sent = takes();
  const c = await render();
  await press(mover(c));
  assert.equal(focused(), "Any Mac");
  for (const [k, at] of [["ArrowDown", "Studio"], ["ArrowDown", "Attic MacBook"], ["End", "Any Mac"], ["ArrowUp", "Old Mini"], ["Home", "Studio"], ["ArrowUp", "Any Mac"]]) {
    await inMenu(k);
    assert.equal(focused(), at, k);
  }
  // The server says something changed meanwhile: the menu and the focus stay.
  await moved();
  assert.equal(focused(), "Any Mac");
  await inMenu("Escape");
  assert.deepEqual([menu(), document.activeElement, sent], [null, mover(c), []]);
});

test("a Linux computer or a Windows PC asks first, unless the job's agent allowed any computer", async () => {
  serve(queue({ waiting: [FERN], helpers: HELPERS }));
  const sent = takes();
  const c = await render();
  await press(mover(c));
  await press(item("DEN"));
  assert.match(dialog()!.textContent!, /^Move it to DEN\?DEN is a Windows PC, where jobs run on Linux\. Fern didn't say this job may run there\.The job's programs must be there, or it fails\.Its results may differ from a Mac's\.What it brings back replaces Fern's files\./);
  await press(inDialog("Back"));
  assert.deepEqual([dialog(), sent, items().length], [null, [], 6], "back in the menu");
  await press(item("tower"));
  assert.match(dialog()!.textContent!, /tower is a Linux computer\./);
  await press(inDialog("Move job"));
  assert.deepEqual([sent, dialog(), menu(), mover(c).textContent], [[["w1", "m2"]], null, null, "Only tower"]);

  line = { ...line, waiting: [{ ...FERN, any: true, to: "any", moves: [...MOVES.slice(0, 5), place("any_mac", "any Mac"), place("any", "any computer", { asked: true })] }] };
  await moved();
  assert.equal(mover(c).textContent, "Any computer");
  await press(mover(c));
  assert.equal(items().at(-1)!.textContent, "Any computerThe first with room · Fern's choice");
  await press(item("tower"));
  assert.deepEqual([dialog(), sent.length], [null, 2]);

  line = { ...line, waiting: [{ ...FERN, to: "here", only: "Studio", moves: MOVES.map((m) => ({ ...m, asked: m.to === "m2" })) }] };
  await moved();
  await press(mover(c));
  await press(item("tower"));
  assert.deepEqual([dialog(), sent.length], [null, 3], "nor to go back to the one its agent named");
});

test("a job that started, ended or was cancelled while its menu or its question was open stays as it is, and the page says so", async () => {
  const c = await (serve(queue()), render());
  const sent = takes();
  const says = () => c.jobs().querySelector("[role=alert]")?.textContent;
  for (const [after, word] of [
    [{ running: [{ ...FERN, state: "running", started_at: ago(0) }] }, "started"],
    [{ finished: [{ ...FERN, state: "cancelled", ended_at: ago(0) }] }, "was cancelled"],
    [{ finished: [{ ...FERN, state: "finished", exit_code: 0, started_at: ago(0), ended_at: ago(0) }] }, "ended"],
  ] as const) {
    line = queue({ waiting: [FERN], helpers: HELPERS });
    await moved();
    await press(mover(c));
    assert.equal(says(), undefined);
    if (word === "started") await press(item("tower"));
    line = queue({ helpers: HELPERS, ...after });
    await moved();
    assert.deepEqual([menu(), dialog(), says()], [null, null, `Fern's heavy job ${word} meanwhile, so it stays as it is.`]);
  }
  // Loft knew first.
  line = queue({ waiting: [FERN], helpers: HELPERS });
  await moved();
  api.moveHeavyJob = async () => Promise.reject(new Error("It no longer waits, so it stays as it is."));
  await press(mover(c));
  await press(item("Attic MacBook"));
  assert.equal(says(), "Couldn't move Fern's heavy job. It no longer waits, so it stays as it is.");
  assert.deepEqual(sent, []);
});

/** Records what is scrolled to, which jsdom has no layout for. */
function scrolls(t: { after: (f: () => void) => void }) {
  const proto = dom.window.HTMLElement.prototype;
  const to: string[] = [];
  proto.scrollIntoView = function (this: HTMLElement) { to.push(this.textContent!); };
  t.after(() => void delete (proto as any).scrollIntoView);
  return to;
}

test("why a job wasn't moved shows beside the jobs that wait, scrolled to", async (t) => {
  const to = scrolls(t);
  serve(queue({ running: [RUNS], waiting: [FERN, WAITS[1]], helpers: HELPERS }));
  const c = await render();
  const beside = () => {
    const at = c.jobs().querySelector("[role=alert]")!.parentElement!;
    return [at.previousElementSibling!.querySelector(".eyebrow")!.textContent, at.nextElementSibling!.querySelector(".eyebrow")!.textContent];
  };
  api.moveHeavyJob = async () => Promise.reject(new Error("Loft is restarting"));
  await press(mover(c));
  await press(item("Attic MacBook"));
  assert.deepEqual([to, beside()], [["Couldn't move Fern's heavy job. Loft is restarting"], ["Running · 1", "Waiting · 2"]]);
  await press(mover(c));
  line = { ...line, waiting: [WAITS[1]], finished: [{ ...FERN, state: "cancelled", ended_at: ago(0) }] };
  await moved();
  assert.deepEqual([to.slice(1), beside()], [["Fern's heavy job was cancelled meanwhile, so it stays as it is."], ["Running · 1", "Waiting · 1"]]);
});

test("the menu opens at its top: the ticked row gets the focus without being scrolled to", async (t) => {
  serve(queue({ waiting: [FERN], helpers: HELPERS }));
  const c = await render();
  const focus = t.mock.method(dom.window.HTMLElement.prototype, "focus");
  await press(mover(c));
  assert.equal(focused(), "Any Mac");
  const call = focus.mock.calls.find((f) => f.this === item("Any Mac"))!;
  assert.deepEqual(call.arguments, [{ preventScroll: true }]);
});

test("the focus follows a job whose row goes away, from its button, its menu or its question", async () => {
  const c = await (serve(queue()), render());
  const row = () => (document.activeElement as HTMLElement).dataset.heavyJob;
  const starts = { running: [{ ...FERN, state: "running", started_at: ago(0) }] };
  const waits = async () => {
    line = queue({ waiting: [FERN, WAITS[1]], helpers: HELPERS });
    await moved();
    await press(mover(c));
  };
  // Moved to a computer with room, it starts at once.
  await waits();
  api.moveHeavyJob = async () => ((line = queue({ waiting: [WAITS[1]], helpers: HELPERS, ...starts })), { ok: true });
  await press(item("Attic MacBook"));
  assert.equal(row(), "running");
  for (const [after, state] of [
    [starts, "running"],
    [{ finished: [{ ...FERN, state: "cancelled", ended_at: ago(0) }] }, "cancelled"],
    [{ finished: [{ ...FERN, state: "finished", exit_code: 0, started_at: ago(0), ended_at: ago(0) }] }, "finished"],
    [{}, undefined],
  ] as const) {
    for (const asks of [false, true]) {
      await waits();
      if (asks) await press(item("tower"));
      line = queue({ waiting: [WAITS[1]], helpers: HELPERS, ...after });
      await moved();
      assert.deepEqual([row(), c.jobs().contains(document.activeElement)], [state, true], `${state}, ${asks ? "question" : "menu"}`);
    }
  }
  // Elsewhere on the page, it stays there.
  line = queue({ waiting: [FERN], helpers: HELPERS });
  await moved();
  c.input().focus();
  line = queue({ helpers: HELPERS, ...starts });
  await moved();
  assert.equal(document.activeElement, c.input());
});

test("a job that can run only on this Mac says so, and why each other place isn't for it", async () => {
  const no = "Its agent named no folder";
  serve(queue({ waiting: [{ ...FERN, to: "here", moves: [place("here", "Studio", { room: true, asked: true }), place("m1", "Attic MacBook", { no }), place("any_mac", "any Mac", { no })] }], helpers: HELPERS }));
  const c = await render();
  assert.equal(mover(c).textContent, "Only Studio");
  await press(mover(c));
  assert.deepEqual(items().map((i) => [i.textContent, i.getAttribute("aria-disabled")]), [["StudioThis Mac · Has room now · Fern's choice", null], ["Attic MacBookMac · Its agent named no folder", "true"], ["Any MacIts agent named no folder", "true"]]);
});

test("a Windows PC and a Linux computer are paused, resumed, removed and given a number as a Mac is", async () => {
  serve(queue({ helpers: [helper("m2", "tower", { system: "linux" }), helper("m3", "DEN", { system: "windows" })] }));
  const c = await render();
  const sent: any[] = [];
  const set = (id: string, more: object) => (line = { ...line, helpers: line.helpers.map((m: any) => (m.id === id ? { ...m, ...more } : m)) });
  api.pauseHelper = async (id: string, paused: boolean) => (sent.push([id, paused]), set(id, { paused }), { ok: true });
  api.saveHelper = async (id: string, at_once: number) => (sent.push([id, at_once]), set(id, { at_once }), { ok: true });
  api.removeHelper = async (id: string) => (sent.push([id, "removed"]), (line = { ...line, helpers: line.helpers.filter((m: any) => m.id !== id) }), { ok: true });
  const button = (name: string) => c.macs().querySelector<HTMLButtonElement>(`button[aria-label="${name}"]`)!;
  for (const [id, name, where] of [["m2", "tower", "that computer's terminal"], ["m3", "DEN", "that PC's PowerShell"]]) {
    await press(button(`Pause ${name}`));
    await press(button(`Resume ${name}`));
    const field = c.macs().querySelector<HTMLInputElement>(`input[aria-label="Heavy jobs at once on ${name}"]`)!;
    await act(async () => {
      Object.getOwnPropertyDescriptor(dom.window.HTMLInputElement.prototype, "value")!.set!.call(field, "4");
      field.dispatchEvent(new dom.window.Event("input", { bubbles: true }));
    });
    await act(async () => void field.dispatchEvent(new dom.window.KeyboardEvent("keydown", { key: "Enter", bubbles: true })));
    await flush();
    await press(button(`Remove ${name}`));
    assert.match(dialog()!.textContent!, /It stops being a helper computer at once\./);
    assert.ok(dialog()!.textContent!.includes(`paste this in ${where}:`));
    assert.doesNotMatch(dialog()!.textContent!, /Mac/);
    await press(inDialog("Remove"));
    assert.deepEqual(sent.splice(0), [[id, true], [id, false], [id, 4], [id, "removed"]]);
  }
  assert.doesNotMatch(c.macs().textContent!, /tower|DEN/);
});

test("a Windows PC and a Linux computer say what they are, and a PC is cleaned up by hand in PowerShell", async () => {
  serve(queue({ helpers: [helper("m1", "Attic MacBook", { system: "mac" }), helper("m2", "tower", { system: "linux" }), helper("m3", "DEN", { system: "windows" })] }));
  const c = await render();
  assert.deepEqual([...c.macs().querySelectorAll("li")].slice(1).map((r) => [...r.querySelectorAll(".chip")].map((x) => x.textContent)), [["Mac", "Online"], ["Linux", "Online"], ["Windows", "Online"]]);
  await press(c.macs().querySelector<HTMLButtonElement>('button[aria-label="Remove DEN"]')!);
  assert.match(dialog()!.textContent!, /paste this in that PC's PowerShell:Copywsl --unregister LoftCancel/);
  // They are in Loft's Linux, which Remove deletes.
  assert.doesNotMatch(dialog()!.textContent!, /Stays: the programs/);
  assert.match(dialog()!.textContent!, /Deleted from that PC: Loft's own Linux with all that is in it, also the programs agents installed there, such as Blender\.Stays: your Windows files and any other Linux you have there\./);
});

test("Remove asks first, saying what is deleted, what stays and how to do it by hand, then takes the Mac off with a toast", async () => {
  serve(queue({ helpers: [helper("m1", "Attic MacBook", { running: 1 }), helper("m2", "Old Mini", { state: "offline", last_seen_at: ago(180) })] }));
  const c = await render();
  const { Toaster } = await vite.ssrLoadModule("/src/components/FloatingBar.tsx");
  const root = createRoot(document.body.appendChild(document.createElement("div")));
  mounted.push(() => act(() => root.unmount()));
  await act(async () => root.render(h(Toaster)));
  const button = (name: string) => c.macs().querySelector<HTMLButtonElement>(`button[aria-label="${name}"]`)!;
  const sent: string[] = [];
  let answer = (_?: Error) => {};
  api.removeHelper = (id: string) => (sent.push(id), new Promise((ok, no) => (answer = (e) => (e ? no(e) : ((line = { ...line, helpers: line.helpers.filter((m: any) => m.id !== id) }), ok({ ok: true }))))));
  const REST = "Deleted from that Mac: Loft's helper, its key, its background service and the agents' workspaces there.Stays: the programs agents installed there, such as Blender.To clean it up yourself, paste this in that Mac's Terminal:Copy" + REMOVE_LINE + "CancelRemove";
  await press(button("Remove Attic MacBook"));
  assert.equal(dialog()!.textContent, "Remove Attic MacBook?It stops being a Helper Mac at once. Its running job goes back to the queue, or fails if it may run only there." + REST);
  await press(inDialog("Cancel"));
  assert.deepEqual([dialog(), sent], [null, []]);
  await press(button("Remove Old Mini"));
  assert.equal(dialog()!.textContent, "Remove Old Mini?It stops being a Helper Mac at once. It is offline, so it cleans itself up when it next connects." + REST);

  await press(inDialog("Remove"));
  await press(inDialog("Remove"));
  assert.deepEqual([sent, inDialog("Remove").getAttribute("aria-busy"), inDialog("Remove").classList.contains("animate-breathe")], [["m2"], "true", true], "sent once");
  await act(async () => answer(new Error("Loft is restarting")));
  await flush();
  assert.equal(dialog()!.querySelector("[role=alert]")!.textContent, "Loft is restarting", "a failed one says why and stays");
  assert.match(c.macs().textContent!, /Old Mini/);
  await press(inDialog("Remove"));
  await act(async () => answer());
  await flush();
  assert.equal(dialog(), null);
  assert.doesNotMatch(c.macs().textContent!, /Old Mini/);
  assert.match(document.body.textContent!, /Old Mini was removed\./);
});

test("with no Tailscale https address the dialog has no line and leads to Other devices", async () => {
  serve(queue());
  api.helperLine = async () => ({ line: null, windows: null });
  const c = await render();
  await add(c);
  assert.equal(dialog()!.textContent, "Add a computerYour other computers reach this Loft through its Tailscale https address, and it has none yet.Turn it on in Settings › Other devices, then come back here.CloseOpen Other devices");
  assert.equal(dialog()!.querySelector("a")!.getAttribute("href"), "/settings/devices#https");
  await press(inDialog("Close"));
  assert.equal(dialog(), null);
});

test("Heavy jobs is right after This Mac, and off a Mac it isn't listed and its address opens General", async () => {
  const { reloadInfo } = await vite.ssrLoadModule("/src/hooks/useOffered.ts");
  serve(queue());
  const pages = (div: Element) => [...div.querySelectorAll("nav[aria-label=Settings] a[href^='/settings/']")].map((a) => a.textContent);
  let c = await render();
  assert.deepEqual(pages(c.div).slice(3, 6), ["This Mac", "Heavy jobs", "Other devices"]);
  assert.equal(c.div.querySelector("#settings-page")!.nextElementSibling!.textContent, "Long commands your agents give to Loft, such as a render or a game test, and the computers that run them.");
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

const RENT = { on: false, kinds: [], price: 0, month: 0, computers: 1, jobs: 5, minutes: 15 };
const KINDS = [
  { kind: "n1-standard-1", gpu: "-", gpus: 0, vram_gb: 0, cpus: 1, ram_gb: 3.75, price: 0.06, at_once: 1 },
  { kind: "n2d-standard-16", gpu: "-", gpus: 0, vram_gb: 0, cpus: 16, ram_gb: 64, price: 0.54, at_once: 2 },
  { kind: "g2-standard-8", gpu: "L4", gpus: 1, vram_gb: 24, cpus: 8, ram_gb: 32, price: 1.1, at_once: 1 },
  { kind: "a10-large", gpu: "A10", gpus: 2, vram_gb: 24, cpus: 30, ram_gb: 200, price: 2.5, at_once: 3 },
  { kind: "h100-big", gpu: "H100", gpus: 1, vram_gb: 80, cpus: 26, ram_gb: 225, price: 9, at_once: 3 },
];
/** A server that rents computers: what is saved. */
function rents(settings: object, more: object = {}, problem: string | null = null, partial = false) {
  const saved: any[] = [];
  const now = (s: object) => serve(queue({ rent: { settings: { ...RENT, ...s }, spent: 0, computers: [], failed: null, ...more } }));
  now(settings);
  api.rentKinds = async () => ({ kinds: KINDS, partial, problem });
  api.saveRent = async (s: any) => (saved.push(s), now(s));
  return saved;
}
const card = (div: HTMLElement) => div.querySelector<HTMLElement>("#heavy-rent")!;
const field = (label: string) => [...dialog()!.querySelectorAll("label")].find((l) => l.textContent!.startsWith(label))!.querySelector("input")!;
const put = (el: HTMLInputElement, v: string) =>
  act(async () => {
    Object.getOwnPropertyDescriptor(dom.window.HTMLInputElement.prototype, "value")!.set!.call(el, v);
    el.dispatchEvent(new dom.window.Event("input", { bubbles: true }));
  });
/** The panel that finds a kind to add, once open. */
const picker = () => document.querySelector<HTMLElement>("[role=dialog][aria-label='Add a kind of computer']");
const search = () => picker()!.querySelector<HTMLInputElement>("[role=combobox]")!;
const offers = () => [...picker()!.querySelectorAll("[role=option]")].map((o) => [...o.querySelectorAll("span:not(:has(span))")].map((e) => e.textContent).join(" | "));
const openPicker = () => press(inDialog("Add a kind…"));
/** Adds a kind as a user does: its name, then Enter. */
const addKind = async (kind: string) => {
  await openPicker();
  await put(search(), kind);
  await key("Enter");
};
const key = async (key: string) => {
  await act(async () => void document.activeElement!.dispatchEvent(new dom.window.KeyboardEvent("keydown", { key, bubbles: true, cancelable: true })));
  await flush();
};

test("renting is off, and turning it on first asks which computers in which order and what they may cost", async () => {
  const saved = rents({});
  const c = await render();
  const on = () => card(c.div).querySelector<HTMLElement>("[role=switch]")!;
  assert.equal(on().getAttribute("aria-checked"), "false");
  assert.match(card(c.div).textContent!, /Spent this month: \$0\.00Choose which computers Loft may rent, and what they may cost\.Set up/);
  await press(on());
  assert.match(dialog()!.textContent!, /none of your keys or logins\. Loft deletes one after 5 minutes with no job, and after 8 hours at most\./);
  assert.deepEqual([field("Jobs to wait for").value, field("Longest wait").value, field("Highest price").value, field("Monthly limit").value], ["5", "15", "", ""]);
  await put(field("Highest price"), "3");
  await addKind("g2-standard-8");
  await addKind("a10-large");
  await press(dialog()!.querySelector<HTMLElement>("[aria-label='Move a10-large up']")!);
  await put(field("Monthly limit"), "40");
  await press(inDialog("Turn on"));
  assert.deepEqual(saved, [{ on: true, kinds: ["a10-large", "g2-standard-8"], price: 3, month: 40, computers: 1, jobs: 5, minutes: 15 }]);
  assert.equal(dialog(), null);
  assert.equal(on().getAttribute("aria-checked"), "true");
  assert.match(card(c.div).textContent!, /\$0\.00 of \$40\.00Up to \$3\.00 an hour, when 5 jobs wait or one has for 15 min\.Change/);
  // Chosen once, the switch works by itself.
  await press(on());
  assert.deepEqual([dialog(), saved[1].on, saved[1].kinds.length], [null, false, 2]);
});

test("a rented computer shows its state, price, time and cost, and one that can't be deleted that it may still cost", async () => {
  const one = (state: string, min: number, stuck: string | null = null) => ({ name: `loft-rent-${state}`, kind: "a10-large", price: 2.5, created_at: ago(min), state, stuck });
  rents({ on: true, kinds: ["a10-large"], price: 3, month: 40 }, { spent: 7.456, computers: [one("running", 60), one("starting", 2), one("deleting", 120, "Brev's tool is logged out. Run brev login in this Mac's Terminal")], failed: "a10-large: no capacity" });
  const c = await render();
  const rows = [...card(c.div).querySelectorAll("li")].map((li) => [...li.children].map((e) => e.textContent));
  assert.deepEqual(rows, [
    ["loft-rent-runningRunning", "a10-large · $2.50 an hour · 1h · $2.50"],
    ["loft-rent-startingStarting", "a10-large · $2.50 an hour · 2m · $0.09"],
    ["loft-rent-deletingCan't delete", "a10-large · $2.50 an hour · 2h · $5.00", "It may still cost money. Loft goes on trying, or delete it in Brev. Brev's tool is logged out. Run brev login in this Mac's Terminal"],
  ]);
  assert.match(card(c.div).textContent!, /Loft couldn't rent a computer the last time: a10-large: no capacity\./);
  assert.match(card(c.div).textContent!, /Spent this month: \$7\.46 of \$40\.00/);
});

test("several at the same time: what they may cost together, and the jobs each has", async () => {
  const one = (n: number) => ({ name: `loft-rent-${n}`, kind: "a10-large", price: 2.5, created_at: ago(60), state: "running", stuck: null });
  const saved = rents({ on: true, kinds: ["a10-large"], price: 3, month: 40 }, { computers: [one(1), one(2)] });
  const on = (id: string, helper: string) => ({ ...RUNS, id, command: `render ${id}`, mac: helper, helper });
  serve({ ...line, running: [on("a", "loft-rent-1"), on("b", "loft-rent-2"), on("c", "loft-rent-2")] });
  const c = await render();
  assert.deepEqual([...card(c.div).querySelectorAll("li")].map((li) => li.textContent!.match(/Kiln Dev · render \w/g)), [["Kiln Dev · render a"], ["Kiln Dev · render b", "Kiln Dev · render c"]]);
  await press(card(c.div).querySelector<HTMLElement>("[aria-label='Change what Loft may rent']")!);
  const hint = (label: string) => field(label).closest("label")!.lastElementChild!.textContent;
  assert.deepEqual([hint("Highest price"), hint("Monthly limit")], ["For each computer. One that costs more isn't rented.", "For all of them together. Loft deletes them when it is reached."]);
  assert.equal(hint("Computers at the same time"), "From 1 to 5. Together they cost up to $3.00 an hour.");
  await put(field("Computers at the same time"), "6");
  assert.equal(hint("Computers at the same time"), "From 1 to 5.");
  await put(field("Computers at the same time"), "2");
  assert.equal(hint("Computers at the same time"), "From 1 to 5. Together they cost up to $6.00 an hour.");
  await press(inDialog("Save"));
  assert.equal(saved[0].computers, 2);
  assert.match(card(c.div).textContent!, /Up to 2 at a time, \$3\.00 an hour each and \$6\.00 together, when 5 jobs wait or one has for 15 min\./);
  // An older server rents one.
  rents({ kinds: ["a10-large"], price: 3, month: 40, computers: undefined });
  assert.match(card((await render()).div).textContent!, /Up to \$3\.00 an hour, when/);
});

test("when one list of kinds can't be read the others can be chosen, and a chosen one that's missing isn't called not offered", async () => {
  const problem = "Loft couldn't read the kinds with a graphics card: Brev's tool didn't answer";
  const saved = rents({ on: true, kinds: ["a100", "n2d-standard-16"], price: 3, month: 40 }, {}, problem, true);
  const c = await render();
  await press(card(c.div).querySelector<HTMLElement>("[aria-label='Change what Loft may rent']")!);
  assert.equal(dialog()!.querySelector("[role=alert]")!.textContent, `${problem}.`);
  assert.deepEqual([...dialog()!.querySelectorAll("li .flex-1")].map((e) => e.textContent), ["a100", "No graphics card · 16 CPUs · 64 GBn2d-standard-16 · $0.54 an hour · 2 jobs at once"]);
  await addKind("n1-standard-1");
  await press(inDialog("Save"));
  assert.deepEqual(saved[0].kinds, ["a100", "n2d-standard-16", "n1-standard-1"], "those chosen before stay, in their order");
});

test("the dialog says what keeps Loft from renting, which kinds aren't offered or cost too much, and why a save failed", async () => {
  rents({ kinds: ["gone", "h100-big"], price: 3, month: 40 }, {}, "Brev's tool is logged out");
  const c = await render();
  await press(card(c.div).querySelector<HTMLElement>("[aria-label='Change what Loft may rent']")!);
  assert.equal(dialog()!.querySelector("[role=alert]")!.textContent, "Brev's tool is logged out.");
  assert.deepEqual([...dialog()!.querySelectorAll("li .flex-1")].map((e) => e.textContent), ["goneNot offered now", "H100 80 GB · 26 CPUs · 225 GBh100-big · $9.00 an hour · 3 jobs at onceOver your highest price"]);
  api.saveRent = async () => {
    throw new Error("Jobs to wait for must be a whole number from 1 to 100");
  };
  await press(inDialog("Save"));
  assert.match(dialog()!.textContent!, /Jobs to wait for must be a whole number from 1 to 100/);
  // An older server has no such card.
  serve(queue());
  assert.equal(card((await render()).div), null);
});

test("a number of jobs or minutes that isn't whole or fits no limit is refused in words, and nothing is sent", async () => {
  const saved = rents({ kinds: ["a10-large"], price: 3, month: 40 });
  const c = await render();
  await press(card(c.div).querySelector<HTMLElement>("[aria-label='Change what Loft may rent']")!);
  for (const [name, good, most, says] of [
    ["Computers at the same time", "1", "5", "Computers at the same time must be a whole number from 1 to 5"],
    ["Jobs to wait for", "5", "100", "Jobs to wait for must be a whole number from 1 to 100"],
    ["Longest wait", "15", "1440", "The longest wait must be a whole number of minutes from 1 to 1440"],
  ]) {
    for (const bad of ["2.5", "0", "", "-1", String(Number(most) + 1)]) {
      await put(field(name), bad);
      await press(inDialog("Save"));
      assert.ok(dialog()!.textContent!.includes(says), `${name} ${bad}`);
      await put(field(name), good);
      assert.ok(!dialog()!.textContent!.includes(says), "typing clears it");
    }
  }
  assert.deepEqual(saved, []);
  await put(field("Jobs to wait for"), "100");
  await press(inDialog("Save"));
  assert.deepEqual([saved.length, saved[0].jobs, dialog()], [1, 100, null]);
});

test("the focus stays in the list after a kind is moved or removed, and goes to the button that adds one after the last", async () => {
  rents({ kinds: ["a", "b", "c"], price: 3, month: 40 });
  const c = await render();
  await press(card(c.div).querySelector<HTMLElement>("[aria-label='Change what Loft may rent']")!);
  const does = async (name: string) => {
    const b = dialog()!.querySelector<HTMLElement>(`[aria-label='${name}']`)!;
    b.focus();
    await press(b);
    return document.activeElement!.getAttribute("aria-label") ?? document.activeElement!.textContent!.trim();
  };
  // Up is off in the first row and Down in the last.
  assert.equal(await does("Move c up"), "Move c up");
  assert.equal(await does("Move c up"), "Move c down");
  assert.equal(await does("Move c down"), "Move c down");
  assert.equal(await does("Move c down"), "Move c up");
  assert.equal(await does("Remove a"), "Remove b");
  assert.equal(await does("Remove c"), "Remove b");
  assert.equal(await does("Remove b"), "Add a kind…");
});

const ONE = "$0.06 | No graphics card · 1 CPU · 4 GB | n1-standard-1";
const SIXTEEN = "$0.54 | No graphics card · 16 CPUs · 64 GB | n2d-standard-16";
const L4 = "$1.10 | L4 24 GB · 8 CPUs · 32 GB | g2-standard-8";
const A10 = "$2.50 | 2 × A10 24 GB · 30 CPUs · 200 GB | a10-large";

test("a kind to rent is found by typing, by its graphics card and by its CPUs, and says how many jobs it runs at once", async () => {
  rents({ price: 3, month: 40 });
  const c = await render();
  await press(card(c.div).querySelector<HTMLElement>("[aria-label='Set up rented computers']")!);
  await openPicker();
  const says = () => picker()!.querySelector("[role=status]")!.textContent;
  assert.deepEqual([offers(), says()], [[ONE, SIXTEEN, L4, A10], "4 kinds, the cheapest first"], "none over the highest price");
  const filter = (name: string) => press([...picker()!.querySelectorAll("button")].find((b) => b.textContent === name)!);
  await filter("With");
  assert.deepEqual(offers(), [L4, A10]);
  await filter("Without");
  await put(search(), "16 cpu");
  assert.deepEqual([offers(), says()], [[SIXTEEN], "1 kind, the cheapest first"]);
  await filter("All");
  await put(search(), "");
  await put(picker()!.querySelector<HTMLInputElement>("[type=number]")!, "16");
  assert.deepEqual(offers(), [SIXTEEN, A10], "at least 16 CPUs");
  await put(search(), "h100");
  assert.deepEqual([offers(), says()], [[], "No kind matches. Your highest price per hour, $3.00, may hide some."]);
  assert.equal(search().getAttribute("aria-activedescendant"), null);
  await key("Enter");
  assert.ok(picker(), "Enter with no match adds nothing");
  await put(search(), "n2d-standard-16");
  await press(picker()!.querySelector<HTMLElement>("[role=option]")!);
  assert.equal(picker(), null);
  assert.deepEqual([...dialog()!.querySelectorAll("li .flex-1")].map((e) => e.textContent), ["No graphics card · 16 CPUs · 64 GBn2d-standard-16 · $0.54 an hour · 2 jobs at once"]);
  await openPicker();
  assert.deepEqual(offers(), [ONE, L4, A10], "one already chosen isn't offered again");
});

test("the keyboard alone finds a kind: the arrows move, Enter adds, Esc closes only the search, and the focus goes back", async () => {
  rents({ price: 3, month: 40 });
  const c = await render();
  await press(card(c.div).querySelector<HTMLElement>("[aria-label='Set up rented computers']")!);
  inDialog("Add a kind…").focus();
  await openPicker();
  assert.equal(document.activeElement, search());
  const lit = () => [document.getElementById(search().getAttribute("aria-activedescendant")!)!, picker()!.querySelector("[aria-selected=true]")!].map((o) => o.lastElementChild!.lastElementChild!.textContent);
  assert.deepEqual(lit(), ["n1-standard-1", "n1-standard-1"]);
  await key("ArrowUp");
  assert.deepEqual(lit(), ["a10-large", "a10-large"]);
  await key("ArrowDown");
  await key("ArrowDown");
  assert.deepEqual(lit(), ["n2d-standard-16", "n2d-standard-16"]);
  await key("Escape");
  assert.deepEqual([picker(), document.activeElement], [null, inDialog("Add a kind…")]);
  await openPicker();
  await key("ArrowDown");
  await key("Enter");
  assert.deepEqual([picker(), document.activeElement], [null, inDialog("Add a kind…")]);
  assert.match(dialog()!.querySelector("li")!.textContent!, /n2d-standard-16/);
});

test("a number with its unit finds that number only, and every word typed counts", async () => {
  const { findKinds } = await vite.ssrLoadModule("/src/lib/heavyJobs.ts");
  const k = (kind: string, cpus: number, ram_gb: number, gpus = 0, gpu = "-", vram_gb = 0) => ({ kind, gpu, gpus, vram_gb, cpus, ram_gb, price: 1, at_once: 1 });
  const all = [k("big", 116, 64), k("c-16", 8, 16), k("plain", 16, 64), k("box_A4000x2", 16, 116, 2, "A4000", 16)];
  const names = (typed: string) => findKinds(all, typed, "all", 0).map((k: { kind: string }) => k.kind);
  for (const [typed, kinds] of [
    ["16 cpu", ["plain", "box_A4000x2"]],
    ["16CPUs", ["plain", "box_A4000x2"]],
    ["16 cpus 64 gb", ["plain"]],
    ["16 gb", ["c-16", "box_A4000x2"]],
    ["64 GB  big", ["big"]],
    ["a4000", ["box_A4000x2"]],
    ["2 x a4000", ["box_A4000x2"]],
    ["no graphics c-", ["c-16"]],
    ["h100", []],
    [" ", ["big", "c-16", "plain", "box_A4000x2"]],
  ] as const)
    assert.deepEqual(names(typed), kinds, typed);
});

test("while the kinds load there is nothing to add from, and a failed load says so and is tried again", async () => {
  rents({ price: 3, month: 40 });
  const kinds = api.rentKinds;
  let fail!: (e: Error) => void;
  api.rentKinds = () => new Promise((_, no) => (fail = no));
  const c = await render();
  await press(card(c.div).querySelector<HTMLElement>("[aria-label='Set up rented computers']")!);
  assert.ok(dialog()!.querySelector("[aria-label='Loading what can be rented']"));
  assert.equal(inDialog("Add a kind…"), undefined);
  await act(async () => fail(new Error("Brev's tool didn't answer")));
  assert.match(dialog()!.textContent!, /Couldn't read what can be rented: Brev's tool didn't answer/);
  api.rentKinds = kinds;
  await press(inDialog("Try again"));
  await openPicker();
  assert.equal(offers().length, 4);
});
