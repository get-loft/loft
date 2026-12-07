// The phone-width rules in jsdom, with `api` stubbed. jsdom has no layout, so the no-sideways-scroll rule is checked by
// what causes it: below the breakpoint every grid on Projects and the Project page has one `minmax(0, 1fr)` column
// (`grid-cols-1`), so a long commit truncates instead of widening the page. Small controls carry the 44px hit area.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h, type ReactNode } from "react";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "requestAnimationFrame", "cancelAnimationFrame"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });
Object.assign(globalThis, { EventSource: class { addEventListener() {} removeEventListener() {} close() {} } });

let vite: ViteDevServer;
let api: Record<string, unknown>;
before(async () => {
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
  ({ api } = await vite.ssrLoadModule("/src/lib/api.ts"));
});
after(() => vite.close());

const LONG = "a-very-long-commit-subject-without-spaces-that-would-push-the-page-sideways-on-a-phone".repeat(2);
const repo = {
  name: "harbor", path: "~/projects/harbor", branch: "main", remote: "git@github.com:octo/harbor.git", github: "octo/harbor",
  ahead: 0, behind: 0, staged: 0, modified: 0, untracked: 0, stashes: 0, branches: 1, total_commits: 4,
  last_commit: { hash: "a1c9f2e00", subject: LONG, author: "Rosa", timestamp: Date.now() / 1000 - 60 },
  daily: Array(182).fill(1), languages: [["TypeScript", 100]], contributors: [], sites: [], error: null,
};
const agent = { id: "a1", name: "Dev", builtin: false, interval_minutes: 60, quiet_hours: [], heartbeat: { probes: [] }, wakes: [],
  schedules: [{ id: "s1", prompt: "Review the open PRs", every: null, time: null, next_at: new Date(Date.now() + 3600e3).toISOString() }] };

/** Stubs every api call to never answer, then the given ones. */
function stub(answers: Record<string, unknown>) {
  for (const k of Object.keys(api)) api[k] = () => new Promise(() => {});
  for (const [k, v] of Object.entries(answers)) api[k] = () => Promise.resolve(v);
}
async function render(path: string, page: string, route = path) {
  const { createRoot } = await import("react-dom/client");
  const { MemoryRouter, Routes, Route } = await vite.ssrLoadModule("/test/withRouter.ts");
  const { default: Page } = await vite.ssrLoadModule(page);
  const div = document.body.appendChild(document.createElement("div"));
  await act(async () => createRoot(div).render(h(MemoryRouter, { initialEntries: [path] }, h(Routes, null, h(Route, { path: route, element: h(Page) })))));
  await act(async () => new Promise((r) => setTimeout(r, 20)));
  return div;
}
async function renderEl(el: ReactNode) {
  const { createRoot } = await import("react-dom/client");
  const div = document.body.appendChild(document.createElement("div"));
  await act(async () => createRoot(div).render(el));
  await act(async () => new Promise((r) => setTimeout(r, 20)));
  return div;
}
/** Grids with no column template below the breakpoint: their one column grows to fit its widest content. */
const growingGrids = (div: Element) =>
  [...div.querySelectorAll(".grid")].filter((g) => !g.className.split(/\s+/).some((c) => c.startsWith("grid-cols-"))).map((g) => g.className);
const hit44 = (el: Element | null | undefined) => !!el && el.classList.contains("hit-44");

test("Projects, its skeleton and the Project page use one column on a phone, so a long commit can't scroll them sideways", async () => {
  stub({});
  const skeleton = await render("/projects", "/src/pages/Projects.tsx");
  assert.ok(skeleton.querySelector(".skeleton"), "the skeleton shows");
  assert.deepEqual(growingGrids(skeleton), []);

  stub({ repos: [repo], github: {}, tasks: [], deliverySummaries: [], activity: { commits: [{ hash: "a1c9f2e00", subject: LONG, author: "Rosa", login: null, timestamp: Date.now() / 1000 - 60, insertions: 1, deletions: 0 }], contributors: [] } });
  await act(async () => (await vite.ssrLoadModule("/src/hooks/lists.ts")).reposList.reload());
  const projects = await render("/projects", "/src/pages/Projects.tsx");
  assert.match(projects.textContent ?? "", /a-very-long-commit/);
  assert.deepEqual(growingGrids(projects), []);
  const page = await render("/projects/harbor", "/src/pages/ProjectPage.tsx", "/projects/:name");
  assert.match(page.textContent ?? "", /a-very-long-commit/);
  assert.deepEqual(growingGrids(page), []);
});

test("Projects calms its cards under reduced motion, and its sort and the Project page's tabs have 44px hit areas", async () => {
  stub({ repos: [repo], github: {}, tasks: [], deliverySummaries: [] });
  const projects = await render("/projects", "/src/pages/Projects.tsx");
  assert.ok(projects.firstElementChild?.classList.contains("motion-calm"));
  const sorts = projects.querySelectorAll("[data-tab]");
  assert.equal(sorts.length, 3);
  assert.ok([...sorts].every(hit44));
  const page = await render("/projects/harbor", "/src/pages/ProjectPage.tsx", "/projects/:name");
  const tabs = page.querySelectorAll("[data-tab]");
  assert.ok(tabs.length >= 2 && [...tabs].every(hit44));
});

test("the help (?), the interview's Close and the Autonomy tab's Cancel have 44px hit areas", async () => {
  stub({ heartbeats: { beats: [] } });
  const { HelpHint } = await vite.ssrLoadModule("/src/components/HelpHint.tsx");
  const { InterviewView } = await vite.ssrLoadModule("/src/pages/agents/InterviewView.tsx");
  const { AutonomyTab } = await vite.ssrLoadModule("/src/pages/agents/AutonomyTab.tsx");
  const { MemoryRouter } = await vite.ssrLoadModule("/test/withRouter.ts");
  const help = await renderEl(h(HelpHint, { label: "Sweep" }, "Long text"));
  assert.ok(hit44(help.querySelector('button[aria-label="More about Sweep"]')));
  const interview = await renderEl(h(MemoryRouter, null, h(InterviewView, { agent, session: null })));
  // The interview is a dialog, drawn on `document.body`.
  assert.ok(interview && hit44(document.querySelector('button[aria-label="Close"][title="Close (Esc)"]')));
  const autonomy = await renderEl(h(MemoryRouter, null, h(AutonomyTab, { agent })));
  assert.ok(hit44(autonomy.querySelector('button[aria-label="Cancel"]')));
});

test("a memory's actions show on a touch screen, not only on hover, each 44px", async () => {
  stub({ memories: [{ id: 7, title: "Use pnpm", content: "", tags: "", created_at: new Date().toISOString(), type: "feedback", source: "user", use_count: 0 }], memoryStatus: { embeddings: "ready" }, endedMemories: [] });
  const { MemoryTab } = await vite.ssrLoadModule("/src/pages/agents/MemoryTab.tsx");
  const div = await renderEl(h(MemoryTab, { agent }));
  const actions = ["Pin", "Edit", "History", "Forget"].map((l) => div.querySelector(`button[aria-label="${l}"]`)!);
  assert.ok(actions.every((b) => b.classList.contains("pointer-coarse:size-11")));
  assert.ok(actions[0].closest("span.ml-auto")!.classList.contains("pointer-coarse:opacity-100"));
});
