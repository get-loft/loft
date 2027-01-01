// Project settings as four pages in jsdom, with `api` stubbed: the old link opens Delivery, each page shows its own
// settings as rows that say "Loft's default" or who set them and when, and a row's control still saves the setting.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h } from "react";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "requestAnimationFrame", "cancelAnimationFrame"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });
Object.assign(globalThis, { EventSource: class { addEventListener() {} removeEventListener() {} close() {} } });
// The LoftFlow card reads two media queries (md, xl), which jsdom lacks: neither matches, as on a phone.
const matchMedia = (q: string) => ({ matches: false, media: q, addEventListener() {}, removeEventListener() {} });
Object.assign(dom.window, { matchMedia });
Object.assign(globalThis, { matchMedia, ResizeObserver: class { observe() {} unobserve() {} disconnect() {} } });

let vite: ViteDevServer;
before(async () => {
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
});
after(() => vite.close());

const ago = (days: number) => new Date(Date.now() - days * 86400_000).toISOString();
const choice = (key: string, label: string, value: string, choices: [string, string, string][], changed: unknown = null) => ({
  key, label, help: `${label} help. More about it.`, kind: "choice", default: choices[0][0], value, changed,
  choices: choices.map(([value, label, help]) => ({ value, label, help })),
});
const onOff = (key: string, label: string, value: string, changed: unknown = null) =>
  choice(key, label, value, [["off", "Off", `${label} is off.`], ["on", "On", `${label} is on.`]], changed);
const team = (key: string, label: string) => choice(key, label, "", [["", "Each agent's own", "New agents start on their template's."], ["opus", "Opus", "Most capable."]]);

// The server's 13 settings, in its order.
const settings = () => [
  choice("ci_mode", "CI mode", "per_ticket", [["per_ticket", "Per ticket", "Each ticket closes only once its CI is green."], ["at_the_end", "At the end", "Checked once at the end."]]),
  { key: "base_branch", label: "Base branch", help: "The branch the next spec PRs start from. Deliveries under way keep theirs.", kind: "branch", default: "", value: "", choices: [], changed: null },
  { key: "ticket_reviewers", label: "Ticket reviewers", help: "Who reviews each ticket.", kind: "reviewers", default: [], value: [], choices: [], changed: null, reviewers: [] },
  { key: "max_rounds", label: "Rounds of changes", help: "How many rounds a ticket gets. It counts from the next round on.", kind: "number", default: 3, value: 3, min: 1, max: 5, unit: "rounds", choices: [], changed: null },
  { key: "ci_grace_minutes", label: "CI grace", help: "How long a commit with no check waits.", kind: "number", default: 10, value: 10, min: 1, max: 120, unit: "minutes", choices: [], changed: null },
  team("team_model", "Team model"),
  team("team_effort", "Team effort"),
  team("team_subagent_model", "Team subagent model"),
  onOff("sccache", "Rust build cache", "on", { at: ago(5), agent: null }),
  onOff("auto_publish", "Publish new issues to GitHub", "on", { at: ago(12), agent: null }),
  choice("comment_approval", "Comments going to GitHub", "ask", [["ask", "Ask for every comment", "Every comment waits for your approval."], ["own", "Auto-approve my own comments", "Yours go straight."], ["all", "Auto-approve everything", "All go straight."]]),
  { ...choice("merge_method", "Merge method", "squash", [["squash", "Squash and merge", "The PR's commits become one commit."], ["merge", "Create a merge commit", "Through a merge commit."], ["rebase", "Rebase and merge", "Replayed one by one."]]), kind: "merge_method" },
  onOff("design_md", "DESIGN.md", "on", { at: ago(2 / 24), agent: { id: "a1", name: "Loft Designer" } }),
];

let saved: [string, string, unknown][] = [];

/** The server's `ci` (#800): its four modes, the project's, and whether it has a recipe. */
const ciView = (o: Record<string, unknown> = {}) => ({
  mode: "per_ticket", loft_ci: false, loft_ci_default: false, has_recipe: true, waiting_for_recipe: false, ask_lead: null,
  modes: [
    { value: "loft_ci", label: "Loft CI", help: "The CI recipe runs on your machine for each ticket. GitHub runs once, on the ready PR.", cost: "1 run per Delivery" },
    { value: "loft_ci_and_github", label: "Loft CI and GitHub", help: "Each ticket waits for the CI recipe and for GitHub's CI.", cost: "every push" },
    { value: "per_ticket", label: "GitHub per ticket", help: "Each ticket waits for GitHub's CI.", cost: "every push" },
    { value: "at_the_end", label: "At the end", help: "No CI per ticket: tickets close on their reviewers. GitHub runs once, on the ready PR.", cost: "1 run per Delivery" },
  ],
  ...o,
});
/** The settings the CI mode is made of, beside the others, when the server sends `ci`. */
const withCi = () => [...settings(), onOff("loft_ci", "Loft CI", "off"), onOff("github_ci_with_loft_ci", "GitHub CI with Loft CI", "off")];

/** Saving the CI mode answers when `answer` says: by default at once, with the mode saved. */
let answerCiMode: (view: any, mode: string) => Promise<any> = (view) => Promise.resolve(view);

async function render(path: string, ci?: Record<string, unknown>) {
  const { createRoot } = await import("react-dom/client");
  const { api } = await vite.ssrLoadModule("/src/lib/api.ts");
  for (const k of Object.keys(api)) api[k] = () => new Promise(() => {});
  let view: any = ci ? { project: "harbor", settings: withCi(), ci } : { project: "harbor", settings: settings() };
  saved = [];
  api.repos = () => Promise.resolve([{ name: "harbor", github: "octo/harbor" }]);
  api.projectSettings = () => Promise.resolve(view);
  api.setProjectSetting = (project: string, key: string, value: unknown) => {
    saved.push([project, key, value]);
    const changed = { at: new Date().toISOString(), agent: null };
    if (key === "ci_mode" && view.ci) {
      const on = value === "loft_ci" || value === "loft_ci_and_github";
      view = { ...view, ci: { ...view.ci, mode: value, loft_ci: on, waiting_for_recipe: on && view.ci.has_recipe === false }, settings: view.settings.map((s: any) => (s.key === "loft_ci" ? { ...s, value: on ? "on" : "off", changed } : s)) };
      return answerCiMode(view, value as string);
    }
    view = { ...view, settings: view.settings.map((s: any) => (s.key === key ? { ...s, value, changed } : s)) };
    return Promise.resolve(view);
  };
  api.projectBranches = () => Promise.resolve({ repo: "octo/harbor", default_branch: "main", branches: ["main", "next"] });
  api.projectMergeMethods = () => Promise.resolve({ repo: "octo/harbor", allowed: ["squash", "merge", "rebase"], method: "squash" });
  api.projectActions = () => Promise.resolve({ project: "harbor", repo: null, why: "Not on GitHub." });
  const { MemoryRouter, Routes, Route, useLocation } = await vite.ssrLoadModule("/test/withRouter.ts");
  const { default: ProjectSettingsPage, OldProjectSettings } = await vite.ssrLoadModule("/src/pages/ProjectSettings.tsx");
  const Where = () => h("output", { id: "where" }, useLocation().pathname);
  const div = document.body.appendChild(document.createElement("div"));
  await act(async () =>
    createRoot(div).render(
      h(MemoryRouter, { initialEntries: [path] },
        h(Where),
        h(Routes, null,
          h(Route, { path: "/projects/:name/settings", element: h(OldProjectSettings) }),
          h(Route, { path: "/projects/:name/settings/:page", element: h(ProjectSettingsPage) }))),
    ),
  );
  await act(async () => new Promise((r) => setTimeout(r, 20)));
  return div;
}

const where = (div: HTMLElement) => div.querySelector("#where")!.textContent;
/** Each row's name and its "default or set by" line, in page order. */
const rows = (div: HTMLElement) =>
  [...div.querySelectorAll(".panel .divide-y > div")].filter((r) => r.querySelector("p.font-mono")).map((r) => [r.querySelector("span.text-fg")!.textContent, r.querySelector("p.font-mono")!.textContent]);

test("the old Project settings link and an unknown page open Delivery", async () => {
  assert.equal(where(await render("/projects/harbor/settings")), "/projects/harbor/settings/delivery");
  assert.equal(where(await render("/projects/harbor/settings/nope")), "/projects/harbor/settings/delivery");
});

test("each page has the header, the left list with it lit, and only its own settings, each saying who set it", async () => {
  const div = await render("/projects/harbor/settings/delivery");
  assert.equal(div.querySelector("h1")!.textContent, "Project settingsocto/harbor", "the title, the repo slug as its count");
  assert.equal(div.querySelector('header a[href="/projects/harbor"]')!.textContent?.trim(), "harbor", "the back link to the project");
  const nav = [...div.querySelectorAll('nav[aria-label="Project settings"] a')].map((a) => [a.textContent, a.getAttribute("href"), a.getAttribute("aria-current")]);
  assert.deepEqual(nav, [
    ["Delivery", "/projects/harbor/settings/delivery", "page"],
    ["Reviewers & team", "/projects/harbor/settings/team", null],
    ["GitHub", "/projects/harbor/settings/github", null],
    ["Build & design", "/projects/harbor/settings/build", null],
  ]);
  assert.deepEqual(rows(div), [["Base branch", "Loft's default"], ["CI mode", "Loft's default"], ["CI grace", "Loft's default"], ["Rounds of changes", "Loft's default"], ["Merge method", "Loft's default"]]);

  assert.deepEqual(rows(await render("/projects/harbor/settings/github")), [["Publish new issues to GitHub", "Set by you 12d ago"], ["Comments going to GitHub", "Loft's default"]]);
  assert.deepEqual(rows(await render("/projects/harbor/settings/build")), [["Rust build cache", "Set by you 5d ago"], ["DESIGN.md", "Set by Loft Designer 2h ago"]]);
  assert.deepEqual(rows(await render("/projects/harbor/settings/team")), [["Model", "Loft's default"], ["Effort", "Loft's default"], ["Subagent model", "Loft's default"]]);
});

test("a row's line is its current choice, with the long explanation behind (?)", async () => {
  const div = await render("/projects/harbor/settings/delivery");
  const ci = [...div.querySelectorAll(".panel .divide-y > div")].find((r) => r.textContent?.startsWith("CI mode"))!;
  assert.match(ci.textContent ?? "", /Each ticket closes only once its CI is green\./);
  assert.ok(ci.querySelector('button[aria-label="More about CI mode"]'), "the (?) holds the help");
  const grace = [...div.querySelectorAll(".panel .divide-y > div")].find((r) => r.textContent?.startsWith("CI grace"))!;
  assert.equal(grace.querySelector('button[aria-label^="More about"]'), null, "a one-sentence help has no (?)");
});

test("the GitHub page keeps the read-only Actions minutes; Reviewers & team has the LoftFlow and Apply to the team now", async () => {
  assert.match((await render("/projects/harbor/settings/github")).textContent ?? "", /GitHub Actions[\s\S]*Not on GitHub\./);
  const team = await render("/projects/harbor/settings/team");
  assert.match(team.textContent ?? "", /Team model/);
  assert.ok([...team.querySelectorAll("button")].some((b) => b.textContent === "Apply to the team now"));
});

test("the controls save the setting as before, and the row then says you set it", async () => {
  const div = await render("/projects/harbor/settings/delivery");
  const five = [...div.querySelectorAll('[role="group"][aria-label="Rounds of changes"] button')].find((b) => b.textContent === "5") as HTMLButtonElement;
  await act(async () => five.click());
  await act(async () => new Promise((r) => setTimeout(r, 10)));
  assert.deepEqual(saved, [["harbor", "max_rounds", 5]]);
  assert.equal(five.getAttribute("aria-pressed"), "true");
  assert.deepEqual(rows(div)[3], ["Rounds of changes", "Set by you just now"]);

  const build = await render("/projects/harbor/settings/build");
  await act(async () => (build.querySelector('[role="switch"][aria-label="Rust build cache"]') as HTMLButtonElement).click());
  await act(async () => new Promise((r) => setTimeout(r, 10)));
  assert.deepEqual(saved, [["harbor", "sccache", "off"]]);
  assert.match(build.textContent ?? "", /Rust build cache is off\./, "the line follows the choice");

  const github = await render("/projects/harbor/settings/github");
  const select = github.querySelector('select[aria-label="Comments going to GitHub"]') as HTMLSelectElement;
  select.value = "all";
  await act(async () => select.dispatchEvent(new dom.window.Event("change", { bubbles: true })));
  await act(async () => new Promise((r) => setTimeout(r, 10)));
  assert.deepEqual(saved, [["harbor", "comment_approval", "all"]]);
});

test("another page of the list opens at its top", async () => {
  const div = await render("/projects/harbor/settings/delivery");
  const scroller = div.querySelector<HTMLElement>(".overflow-y-auto")!;
  // jsdom has no layout, so `scrollTop` is always 0: a writable one stands in for the browser's.
  Object.defineProperty(scroller, "scrollTop", { value: 400, writable: true, configurable: true });
  await act(async () => div.querySelector<HTMLElement>('nav[aria-label="Project settings"] a[href="/projects/harbor/settings/github"]')!.click());
  await act(async () => new Promise((r) => setTimeout(r, 20)));
  assert.equal(where(div), "/projects/harbor/settings/github");
  assert.equal(scroller.scrollTop, 0);
});

/** The CI mode row and its options: each option's name, whether it's chosen, its cost and what it does. */
const ciRow = (div: HTMLElement) => div.querySelector<HTMLElement>("[data-ci-mode-row]")!;
const radios = (div: HTMLElement) => [...ciRow(div).querySelectorAll<HTMLButtonElement>('[role="radio"]')];
const chosen = (div: HTMLElement) => radios(div).find((r) => r.getAttribute("aria-checked") === "true")?.closest("[data-ci-mode]")?.getAttribute("data-ci-mode");
const settle = () => act(async () => new Promise((r) => setTimeout(r, 20)));

test("CI mode is one row of four modes, each with what it does and its cost, in place of CI mode and GitHub CI with Loft CI", async () => {
  const div = await render("/projects/harbor/settings/delivery", ciView());
  assert.deepEqual(rows(div), [["Base branch", "Loft's default"], ["CI mode", "Loft's default"], ["CI grace", "Loft's default"], ["Rounds of changes", "Loft's default"], ["Merge method", "Loft's default"]], "Loft CI and GitHub CI with Loft CI have no row of their own");
  const row = ciRow(div);
  assert.match(row.textContent ?? "", /How each ticket of a Delivery is checked, and what it costs in GitHub Actions minutes\./);
  assert.ok(row.querySelector('button[aria-label="More about CI mode"]'), "the (?)");
  assert.equal(row.querySelector('[role="radiogroup"]')?.getAttribute("aria-label"), "CI mode");
  assert.deepEqual(radios(div).map((r) => r.textContent), [
    "Loft CIActions: 1 run per DeliveryThe CI recipe runs on your machine for each ticket. GitHub runs once, on the ready PR.",
    "Loft CI and GitHubActions: every pushEach ticket waits for the CI recipe and for GitHub's CI.",
    "GitHub per ticketActions: every pushEach ticket waits for GitHub's CI.",
    "At the endActions: 1 run per DeliveryNo CI per ticket: tickets close on their reviewers. GitHub runs once, on the ready PR.",
  ]);
  assert.equal(chosen(div), "per_ticket");
  assert.deepEqual(radios(div).map((r) => r.tabIndex), [-1, -1, 0, -1], "one tab stop, on the chosen mode");
  assert.match(row.textContent ?? "", /Applies from the next Delivery\. Deliveries under way keep the CI mode they started with\./);
  // A recipe in the repo while Loft CI is off stays there, ignored.
  assert.equal(row.querySelector("[data-recipe-ignored]")?.textContent, "loft-ci.toml stays in the repo: Loft ignores it while Loft CI is off.");
  assert.equal(row.querySelector("[data-recipe-ignored] .font-mono")?.textContent, "loft-ci.toml");
  assert.equal(row.querySelectorAll(".chip").length, 0, "with a recipe nothing needs one");
});

test("picking a mode saves it at once: the list breathes until the server answers, then moves and says you set it", async () => {
  let answer!: () => void;
  answerCiMode = (view) => new Promise((r) => (answer = () => r(view)));
  try {
    const div = await render("/projects/harbor/settings/delivery", ciView());
    await act(async () => radios(div)[3].click());
    assert.deepEqual(saved, [["harbor", "ci_mode", "at_the_end"]]);
    const group = ciRow(div).querySelector('[role="radiogroup"]')!;
    assert.match(group.className, /animate-breathe/);
    assert.equal(group.getAttribute("aria-disabled"), "true");
    assert.equal(chosen(div), "per_ticket", "the radio moves only once the server answers");
    await act(async () => radios(div)[0].click());
    assert.equal(saved.length, 1, "nothing else is picked while it saves");
    await act(async () => answer());
    await settle();
    assert.equal(chosen(div), "at_the_end");
    assert.doesNotMatch(group.className, /animate-breathe/);
    assert.equal(rows(div)[1][1], "Set by you just now");
    assert.equal(document.querySelector('[role="dialog"]'), null, "no confirmation");

    // The arrows pick the next mode, and save it too.
    answerCiMode = (view) => Promise.resolve(view);
    await act(async () => group.dispatchEvent(new dom.window.KeyboardEvent("keydown", { key: "ArrowUp", bubbles: true })));
    await settle();
    assert.deepEqual(saved.at(-1), ["harbor", "ci_mode", "per_ticket"]);
    assert.equal(chosen(div), "per_ticket");
  } finally {
    answerCiMode = (view) => Promise.resolve(view);
  }
});

test("a save that fails says why under the list, and the mode stays", async () => {
  answerCiMode = () => Promise.reject(new Error("CI mode takes `loft_ci`."));
  try {
    const div = await render("/projects/harbor/settings/delivery", ciView({ mode: "at_the_end" }));
    await act(async () => radios(div)[1].click());
    await settle();
    const alert = ciRow(div).querySelector('[role="alert"]');
    assert.match(alert?.textContent ?? "", /^Couldn't save the CI mode: .*CI mode takes `loft_ci`\.$/);
    assert.match(alert?.className ?? "", /text-bad/);
    assert.equal(chosen(div), "at_the_end");
  } finally {
    answerCiMode = (view) => Promise.resolve(view);
  }
});

test("without a recipe the Loft CI modes say they need one; chosen, Loft CI waits for it, with the Lead to ask now", async () => {
  const lead = { agent_id: "lead-1", agent_name: "Harbor Lead", message: "Set up Loft CI for harbor" };
  const none = await render("/projects/harbor/settings/delivery", ciView({ has_recipe: false }));
  assert.deepEqual(radios(none).map((r) => r.querySelector(".chip")?.textContent ?? null), ["needs a CI recipe", "needs a CI recipe", null, null]);
  assert.ok(radios(none).every((r) => !r.disabled), "nothing is disabled");
  assert.equal(ciRow(none).querySelector("[data-waiting-for-recipe]"), null);
  assert.equal(ciRow(none).querySelector("[data-recipe-ignored]"), null);

  const waiting = await render("/projects/harbor/settings/delivery", ciView({ mode: "loft_ci", loft_ci: true, has_recipe: false, waiting_for_recipe: true, ask_lead: lead }));
  const block = ciRow(waiting).querySelector("[data-waiting-for-recipe]")!;
  assert.equal(block.closest("[data-ci-mode]")?.getAttribute("data-ci-mode"), "loft_ci", "inside the chosen mode");
  assert.match(block.textContent ?? "", /^On, waiting for the CI recipe\.Until it applies, tickets wait for GitHub's CI\. If no one asks first, the next Delivery starts with Harbor Lead proposing it\./);
  assert.equal(block.querySelector("[data-ask-lead-recipe]")?.textContent, "Ask Harbor Lead now");
  assert.match(block.querySelector("[data-ask-lead-recipe]")?.className ?? "", /max-md:w-full/, "the width of the block on a phone");

  const alone = await render("/projects/harbor/settings/delivery", ciView({ mode: "loft_ci_and_github", loft_ci: true, has_recipe: false, waiting_for_recipe: true, ask_lead: null }));
  const lonely = ciRow(alone).querySelector("[data-waiting-for-recipe]")!;
  assert.match(lonely.textContent ?? "", /Add loft-ci\.toml to the base branch: docs\/loft-ci\.md has its format\./);
  assert.equal(lonely.querySelector("[data-ask-lead-recipe]"), null);
});

test("under the CI modes, what the next Delivery will really wait for follows the mode, as a warning when no CI can run", async () => {
  const text = "No CI recipe. Each ticket and the ready PR wait for GitHub's CI, where `Builds` can run.";
  const div = await render("/projects/harbor/settings/delivery", ciView({ has_recipe: false, will_run: { warning: null, text } }));
  const said = () => div.querySelector("[data-will-run]")!;
  assert.equal(said().textContent, text.replaceAll("`", ""));
  assert.equal(said().querySelector(".font-mono")!.textContent, "Builds", "a workflow's name in mono");
  assert.equal(said().getAttribute("data-will-run"), "true", "a plain line");

  answerCiMode = (view) => Promise.resolve({ ...view, ci: { ...view.ci, will_run: { warning: "No CI will run, as far as Loft can see.", text: "No CI recipe, and the workflow `Tests` is turned off on GitHub." } } });
  await act(async () => div.querySelector<HTMLElement>('[data-ci-mode="at_the_end"] [role="radio"]')!.click());
  answerCiMode = (view) => Promise.resolve(view);
  assert.equal(said().getAttribute("data-will-run"), "warning");
  assert.equal(said().textContent, "No CI will run, as far as Loft can see.No CI recipe, and the workflow Tests is turned off on GitHub.");

  // Loft CI waiting for its recipe says it in its own block, the only one.
  const will_run = { warning: "No CI will run until a CI recipe applies, as far as Loft can see.", text: "No CI recipe, and the workflow `Tests` is turned off on GitHub." };
  const waiting = await render("/projects/harbor/settings/delivery", ciView({ mode: "loft_ci", loft_ci: true, has_recipe: false, waiting_for_recipe: true, will_run }));
  assert.equal(waiting.querySelector("[data-will-run]"), null);
  const block = waiting.querySelector("[data-waiting-for-recipe]")!.textContent!;
  assert.ok(block.startsWith("On, waiting for the CI recipe.No CI recipe, and the workflow Tests is turned off on GitHub."), block);
  assert.doesNotMatch(block, /tickets wait for GitHub's CI/);

  // A project with no GitHub repo has nothing to say.
  const local = await render("/projects/harbor/settings/delivery", ciView({ will_run: null }));
  assert.equal(local.querySelector("[data-will-run]"), null);
});
