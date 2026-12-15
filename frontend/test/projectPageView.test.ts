// The Project page in jsdom, with `api` stubbed: the Overview shows what the repo drawer did, a panel that fails says so
// with Try again while the others keep working, and the header's Settings button opens the Project settings.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h } from "react";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/projects/harbor", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "requestAnimationFrame", "cancelAnimationFrame"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });
Object.assign(globalThis, { EventSource: class { addEventListener() {} removeEventListener() {} close() {} } });

let vite: ViteDevServer;
before(async () => {
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
});
after(() => vite.close());

const repo = {
  name: "harbor", path: "~/projects/harbor", branch: "main", remote: "git@github.com:octo/harbor.git", github: "octo/harbor",
  ahead: 2, behind: 0, staged: 0, modified: 1, untracked: 0, stashes: 0, branches: 3, total_commits: 400, last_commit: null,
  daily: Array(182).fill(1), languages: [["TypeScript", 71], ["Swift", 18]], contributors: [],
  sites: [{ name: "harbor-preview", url: "http://box:20261", description: null, group: null, private: false }], error: null,
};

async function render(path: string, stub: (api: any) => void, go?: (to: (path: string) => Promise<void>) => void) {
  const { createRoot } = await import("react-dom/client");
  const { api } = await vite.ssrLoadModule("/src/lib/api.ts");
  for (const k of Object.keys(api)) api[k] = () => Promise.resolve(null);
  // Another project too, for a page that moves to it: the list is shared by every page, so every test has it.
  api.repos = () => Promise.resolve([repo, { ...repo, name: "kiln", path: "~/projects/kiln", github: "octo/kiln", remote: "git@github.com:octo/kiln.git" }]);
  api.tasks = () => Promise.resolve([]);
  api.deliverySummaries = () => Promise.resolve([]);
  api.github = () => Promise.resolve({ harbor: { slug: "octo/harbor", stars: 1, forks: 0, watchers: 0, default_branch: "main", description: "A small chat app with voice notes.", error: null,
    pulls: [{ number: 212, title: "Voice notes in chat", author: "dev-agent", url: "https://github.com/octo/harbor/pull/212", draft: false, labels: [], comments: 0, created_at: "", updated_at: new Date().toISOString() }], issues: [] } });
  api.projectActions = () => Promise.resolve({ project: "harbor", repo: null, why: "Not on GitHub." });
  api.loftCiRecipe = () => Promise.resolve({ on: false, file: "loft-ci.toml", why: "harbor has no Loft CI: there's no loft-ci.toml on `main`.", ask_lead: null });
  stub(api);
  const { createMemoryRouter, RouterProvider } = await vite.ssrLoadModule("/test/withRouter.ts");
  const { default: ProjectPage } = await vite.ssrLoadModule("/src/pages/ProjectPage.tsx");
  const div = document.body.appendChild(document.createElement("div"));
  const router = createMemoryRouter([{ path: "/projects/:name", element: h(ProjectPage) }], { initialEntries: [path] });
  go?.(async (to) => {
    await act(async () => router.navigate(to));
    await act(async () => new Promise((r) => setTimeout(r, 20)));
  });
  await act(async () => createRoot(div).render(h(RouterProvider, { router })));
  await act(async () => new Promise((r) => setTimeout(r, 20)));
  return div;
}

test("the Overview shows the project's details, and a failed panel offers Try again while the others work", async () => {
  let fail = true;
  const div = await render("/projects/harbor", (api) => {
    api.activity = () =>
      fail
        ? Promise.reject(new Error("git log failed"))
        : Promise.resolve({ commits: [{ hash: "a1c9f2e00", subject: "Record button states", author: "Rosa", login: "rosa-lima", timestamp: Date.now() / 1000 - 2400, insertions: null, deletions: null }],
            contributors: [{ name: "Rosa", login: "rosa-lima", commits: 96, last: Date.now() / 1000 - 2400, daily: Array(182).fill(0) }] });
  });
  const text = () => div.textContent ?? "";
  for (const s of ["harbor", "A small chat app with voice notes.", "Open repository", "Settings", "main", "~1 modified", "harbor-preview", "Pull requests · 1", "Voice notes in chat", "TypeScript", "No Delivery is running.", "Not on GitHub."]) {
    assert.ok(text().includes(s), `shows ${s}`);
  }
  assert.match(text(), /Couldn't read the commits: git log failed/);
  assert.equal(div.querySelectorAll('[aria-label="Loading the commits"]').length, 0, "not busy once they fail");
  assert.match(text(), /Couldn't read the contributors: git log failed/);
  const retry = [...div.querySelectorAll("button")].find((b) => b.textContent === "Try again")!;
  assert.ok(retry, "Try again");
  fail = false;
  await act(async () => retry.click());
  await act(async () => new Promise((r) => setTimeout(r, 20)));
  assert.doesNotMatch(text(), /Couldn't read/);
  assert.match(text(), /Record button states/);
  assert.match(text(), /rosa-lima · a1c9f2e/);
});

test("Recent commits shows a skeleton while the commits load, then the commits", async () => {
  let answer!: (v: unknown) => void;
  const div = await render("/projects/harbor", (api) => {
    api.activity = () => new Promise((r) => (answer = r));
  });
  // #936: the skeleton tells a screen reader the list is loading, as the #926 dialogs do.
  assert.ok(div.querySelector('[aria-busy="true"][aria-label="Loading the commits"] .skeleton'), "a busy skeleton while the commits load");
  await act(async () => answer({ commits: [{ hash: "b2d0e1f00", subject: "Ship the waveform", author: "Rosa", login: "rosa-lima", timestamp: Date.now() / 1000 - 60, insertions: null, deletions: null }], contributors: [] }));
  await act(async () => new Promise((r) => setTimeout(r, 20)));
  assert.equal(div.querySelectorAll('[aria-label="Loading the commits"], [aria-busy="true"]').length, 0, "not busy once they load");
  assert.match(div.textContent ?? "", /Ship the waveform/);
});

test("the header shows Settings, then Open repository, and no Overview / Settings switch", async () => {
  const div = await render("/projects/harbor", () => {});
  const actions = [...div.querySelectorAll("header a")].map((a) => [a.textContent?.trim(), a.getAttribute("href")]);
  assert.deepEqual(actions, [["Settings", "/projects/harbor/settings/delivery"], ["Open repository", "https://github.com/octo/harbor"]]);
  assert.equal(div.querySelector('nav[aria-label="Project page"]'), null, "no Overview / Settings switch");
  assert.doesNotMatch(div.textContent ?? "", /Overview/);
});

/** The Loft CI panel: the section whose eyebrow says so. */
const loftCiPanel = (div: HTMLElement) => [...div.querySelectorAll("section")].find((s) => s.querySelector(".eyebrow")?.textContent === "Loft CI")!;

test("the Loft CI panel shows it on, the recipe that counts with each command's timeout, and how GitHub's CI is waited for", async () => {
  const recipe = { on: true, file: "loft-ci.toml", branch: "main", github_ci_with_loft_ci: false, prepare: [{ name: "install", run: "pnpm install --frozen-lockfile", timeout: "10m" }], check: [{ name: "lint", run: "pnpm lint", timeout: "5m" }, { name: "test", run: "pnpm test", timeout: "20m" }] };
  let answer = recipe as Record<string, unknown>;
  const div = await render("/projects/harbor", (api) => {
    api.loftCiRecipe = () => Promise.resolve(answer);
  });
  const panel = loftCiPanel(div);
  assert.equal(panel.querySelector("[data-loft-ci]")?.textContent, "on");
  const text = panel.textContent ?? "";
  assert.match(text, /CI recipe on main · loft-ci\.toml/);
  assert.match(text, /Prepare/i);
  assert.deepEqual([...panel.querySelectorAll("[data-loft-ci-step]")].map((r) => [...r.children].map((c) => c.textContent)), [["install", "pnpm install --frozen-lockfile", "10m"], ["lint", "pnpm lint", "5m"], ["test", "pnpm test", "20m"]]);
  assert.match(text, /GitHub's CI: checked once, on the ready PR\./);
  const change = [...panel.querySelectorAll("a")].find((a) => a.textContent === "Change")!;
  assert.equal(change.getAttribute("href"), "/projects/harbor/settings/delivery", "Change opens Project settings › Delivery");
  assert.equal(panel.querySelectorAll("input, [role=switch]").length, 0, "no toggle on the panel");

  // Waiting for GitHub's CI on every ticket too; and a recipe that isn't valid says what's wrong in place of its commands.
  answer = { ...recipe, github_ci_with_loft_ci: true };
  const again = await render("/projects/harbor", (api) => (api.loftCiRecipe = () => Promise.resolve(answer)));
  assert.match(loftCiPanel(again).textContent ?? "", /GitHub's CI: also waited for on every ticket\./);
  answer = { on: true, file: "loft-ci.toml", github_ci_with_loft_ci: false, invalid: "loft-ci.toml on `main` isn't a valid CI recipe: missing field `timeout`" };
  const bad = loftCiPanel(await render("/projects/harbor", (api) => (api.loftCiRecipe = () => Promise.resolve(answer))));
  assert.match(bad.querySelector("[data-loft-ci-invalid]")?.textContent ?? "", /isn't a valid CI recipe: missing field timeout/);
  assert.equal(bad.querySelectorAll("[data-loft-ci-step]").length, 0);
  // TOML's error is several lines, a caret under the column: they stay lines, and the branch stays on the top line.
  const why = "loft-ci.toml on `main` isn't a valid CI recipe: TOML parse error at line 1, column 1\n  |\n1 | [[check]]\n  | ^^^^^^^^^\nmissing field `run`";
  answer = { on: true, file: "loft-ci.toml", branch: "main", github_ci_with_loft_ci: false, invalid: why };
  const toml = loftCiPanel(await render("/projects/harbor", (api) => (api.loftCiRecipe = () => Promise.resolve(answer))));
  assert.match(toml.textContent ?? "", /CI recipe on main · loft-ci\.toml/);
  const shown = toml.querySelector("[data-loft-ci-invalid]")!;
  assert.match(shown.querySelector("p")?.textContent ?? "", /^loft-ci\.toml on main isn't a valid CI recipe: TOML parse error at line 1, column 1$/);
  assert.equal(shown.querySelector("pre")?.textContent, "  |\n1 | [[check]]\n  | ^^^^^^^^^\nmissing field `run`");
});

test("without a recipe the Loft CI panel says it's off and how to turn it on, and asks the Lead for a recipe", async () => {
  const sent: [string, string][] = [];
  let send!: () => void;
  const div = await render("/projects/harbor", (api) => {
    api.loftCiRecipe = () => Promise.resolve({ on: false, file: "loft-ci.toml", why: "no recipe", ask_lead: { agent_id: "lead-1", agent_name: "Harbor Lead", message: "Set up Loft CI for harbor" } });
    api.send = (id: string, text: string) => {
      sent.push([id, text]);
      return new Promise<void>((r) => (send = r));
    };
  });
  const panel = loftCiPanel(div);
  assert.equal(panel.querySelector("[data-loft-ci]")?.textContent, "off");
  assert.match(panel.textContent ?? "", /Off: harbor has no CI recipe, so its Deliveries wait for GitHub's CI on every ticket\./);
  assert.match(panel.textContent ?? "", /Harbor Lead can propose one from the repo's workflows, in a PR\. Loft CI turns on when you merge it\./);
  const ask = panel.querySelector<HTMLButtonElement>("[data-ask-lead-recipe]")!;
  assert.equal(ask.textContent, "Ask Harbor Lead for a recipe");
  await act(async () => ask.click());
  assert.deepEqual(sent, [["lead-1", "Set up Loft CI for harbor"]]);
  assert.match(panel.querySelector("[data-ask-lead-recipe]")?.className ?? "", /animate-breathe/, "it breathes while it sends");
  await act(async () => send());
  await act(async () => new Promise((r) => setTimeout(r, 20)));
  assert.match(panel.textContent ?? "", /Sent to Harbor Lead · open its chat/);
  assert.equal([...panel.querySelectorAll("a")].find((a) => a.textContent === "Sent to Harbor Lead · open its chat")?.getAttribute("href"), "/agents/lead-1");

  // No Lead: what to add to turn it on, and no button.
  const none = loftCiPanel(await render("/projects/harbor", () => {}));
  assert.match(none.textContent ?? "", /Add loft-ci\.toml to the repo's base branch to turn Loft CI on/);
  assert.equal(none.querySelector("[data-ask-lead-recipe]"), null);
});

test("what was sent to one project's Lead never shows on another project's page (#703)", async () => {
  const asks: Record<string, object> = {
    harbor: { agent_id: "lead-1", agent_name: "Harbor Lead", message: "Set up Loft CI for harbor" },
    kiln: { agent_id: "lead-2", agent_name: "Kiln Lead", message: "Set up Loft CI for kiln" },
  };
  let to!: (path: string) => Promise<void>;
  const div = await render(
    "/projects/harbor",
    (api) => {
      api.loftCiRecipe = (project: string) => Promise.resolve({ on: false, file: "loft-ci.toml", why: "no recipe", ask_lead: asks[project] });
      api.send = () => Promise.resolve();
    },
    (go) => (to = go),
  );
  await act(async () => loftCiPanel(div).querySelector<HTMLButtonElement>("[data-ask-lead-recipe]")!.click());
  await act(async () => new Promise((r) => setTimeout(r, 20)));
  assert.match(loftCiPanel(div).textContent ?? "", /Sent to Harbor Lead/);
  await to("/projects/kiln");
  const panel = loftCiPanel(div);
  assert.doesNotMatch(panel.textContent ?? "", /Sent to/);
  assert.equal(panel.querySelector("[data-ask-lead-recipe]")?.textContent, "Ask Kiln Lead for a recipe");
});
