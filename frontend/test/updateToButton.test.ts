// Update to in jsdom (#731): one click counts for Settings' button and the status menu's, also after the menu closes and
// opens again; "Updating…" ends once the status stops offering that commit, and when it keeps offering it past the limit
// (the update loop didn't answer) the buttons turn back on and say the update hasn't started.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h, Fragment, useState, type ReactNode } from "react";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/settings", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "MouseEvent", "KeyboardEvent", "CustomEvent", "localStorage", "matchMedia"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });
Object.assign(globalThis, { EventSource: class { addEventListener() {} removeEventListener() {} close() {} }, ResizeObserver: class { observe() {} disconnect() {} } });

let vite: ViteDevServer;
let api: any;
let MemoryRouter: (p: object) => ReactNode;
let UpdateFromView: (p: object) => ReactNode;
let UpdateRow: (p: object) => ReactNode;
let Toaster: () => ReactNode;
let UPDATE_START_MS: number;
let UPDATE_NOT_STARTED: string;
let createRoot: typeof import("react-dom/client").createRoot;
before(async () => {
  ({ createRoot } = await import("react-dom/client"));
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
  ({ api } = await vite.ssrLoadModule("/src/lib/api.ts"));
  ({ MemoryRouter } = await vite.ssrLoadModule("/test/withRouter.ts"));
  ({ UpdateFromView } = await vite.ssrLoadModule("/src/pages/UpdateFrom.tsx"));
  ({ UpdateRow, UPDATE_START_MS, UPDATE_NOT_STARTED } = await vite.ssrLoadModule("/src/components/UpdateStatus.tsx"));
  ({ Toaster } = await vite.ssrLoadModule("/src/components/FloatingBar.tsx"));
});
after(() => vite.close());

/** The status offering `sha` (full) from develop, which waits for the click. */
const offer = (sha: string) => ({ phase: "available", current: "abc1234", branch: "develop", asks: true, default_branch: "main", latest: sha.slice(0, 7), latest_sha: sha, subject: "dev 2", running_agents: 0, error: null, why: null });

/** Settings' Update from and the status menu's Update row on one page, both reading the same status, with a Toaster. */
async function page(first: object) {
  let setStatus: (s: object) => void = () => {};
  let setOpen: (v: boolean) => void = () => {};
  function Page() {
    const [s, set] = useState(first);
    const [open, so] = useState(true);
    setStatus = set;
    setOpen = so;
    return h(Fragment, null, h(UpdateFromView, { value: "", saved: "develop", status: s, live: true, onChange() {} }), open ? h(UpdateRow, { s, live: true }) : null, h(Toaster));
  }
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  await act(async () => root.render(h(MemoryRouter as any, {}, h(Page))));
  return {
    div,
    settings: () => div.querySelector<HTMLButtonElement>("[data-update-to] button"),
    bar: () => div.querySelector<HTMLButtonElement>("[data-update] button"),
    // The Toaster's pill; Settings' status line is a status too, but not a floating one.
    toasts: () => [...div.querySelectorAll(".fixed[role=status]")].map((e) => e.textContent),
    status: (s: object) => act(async () => setStatus(s)),
    menu: (v: boolean) => act(async () => setOpen(v)),
    unmount: () => act(() => root.unmount()),
  };
}

test("a click in Settings turns the status menu's Update to into Updating… too, also once the menu opens again, and the other way round", async () => {
  const posts: string[] = [];
  api.installUpdate = async (sha: string) => (posts.push(sha), { ok: true });
  const a = "a".repeat(40);
  const p = await page(offer(a));
  assert.equal(p.bar()!.textContent, "Update to aaaaaaa");
  await act(async () => void p.settings()!.click());
  assert.deepEqual(posts, [a]);
  for (const b of [p.settings()!, p.bar()!]) assert.deepEqual([b.textContent, b.disabled], ["Updating…", true]);
  await p.menu(false);
  await p.menu(true);
  assert.deepEqual([p.bar()!.textContent, p.bar()!.disabled], ["Updating…", true], "reopened: still sent");
  await act(async () => void p.bar()!.click());
  assert.equal(posts.length, 1, "one click");

  // The branch moves on: the new commit's click, this time in the status menu, holds Settings' button too.
  const b = "b".repeat(40);
  await p.status(offer(b));
  assert.deepEqual([p.settings()!.textContent, p.settings()!.disabled], ["Update to bbbbbbb", false]);
  await act(async () => void p.bar()!.click());
  for (const x of [p.settings()!, p.bar()!]) assert.deepEqual([x.textContent, x.disabled], ["Updating…", true]);
  await act(async () => void p.settings()!.click());
  assert.deepEqual(posts, [a, b]);
  await p.status({ ...offer(b), phase: "updating" });
  await p.unmount();
});

test("Updating… ends once the status stops offering that commit, so the same commit offered again can be clicked", async () => {
  api.installUpdate = async () => ({ ok: true });
  const c = "c".repeat(40);
  const p = await page(offer(c));
  await act(async () => void p.bar()!.click());
  assert.equal(p.bar()!.textContent, "Updating…");
  // The loop took the click; its check then failed (a fetch that gave up), and a later one offers the commit again.
  await p.status({ ...offer(c), phase: "waiting" });
  assert.equal(p.bar(), null, "no Update to while it waits");
  await p.status({ ...offer(c), phase: "blocked", why: "Couldn't fetch updates: origin didn't answer in 30 seconds." });
  await p.status(offer(c));
  for (const x of [p.settings()!, p.bar()!]) assert.deepEqual([x.textContent, x.disabled], ["Update to ccccccc", false]);
  await p.unmount();
});

test("a status still offering the clicked commit past the limit turns Update to back on and says the update hasn't started", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  api.installUpdate = async () => ({ ok: true });
  const d = "d".repeat(40);
  const p = await page(offer(d));
  await act(async () => void p.bar()!.click());
  assert.equal(p.bar()!.textContent, "Updating…");
  await act(async () => t.mock.timers.tick(UPDATE_START_MS - 1));
  assert.equal(p.bar()!.textContent, "Updating…", "not before the limit");
  assert.equal(p.div.querySelector("[data-not-started]"), null);
  assert.deepEqual(p.toasts(), []);
  await act(async () => t.mock.timers.tick(1));
  for (const x of [p.settings()!, p.bar()!]) assert.deepEqual([x.textContent, x.disabled], ["Update to ddddddd", false]);
  // Clicked in the status menu: a toast says so. Settings says so under its button.
  assert.deepEqual(p.toasts(), [UPDATE_NOT_STARTED]);
  assert.equal(p.div.querySelector("[data-not-started]")!.textContent, UPDATE_NOT_STARTED);
  // A new click starts over: Updating… again, and the line goes.
  await act(async () => void p.settings()!.click());
  assert.equal(p.settings()!.textContent, "Updating…");
  assert.equal(p.div.querySelector("[data-not-started]"), null);
  await p.status({ ...offer(d), phase: "updating" });
  await p.unmount();
});

test("a refused click turns every Update to back on, with the refusal as a toast", async () => {
  const why = "Not installed: develop moved on. Loft now offers fffffff.";
  api.installUpdate = async () => {
    throw new Error(why);
  };
  const e = "e".repeat(40);
  const p = await page(offer(e));
  await act(async () => void p.bar()!.click());
  for (const x of [p.settings()!, p.bar()!]) assert.deepEqual([x.textContent, x.disabled], ["Update to eeeeeee", false]);
  assert.deepEqual(p.toasts(), [why]);
  await p.unmount();
});
