// A group's LoftFlow (#1187): the flow button on each group's header in the Agents list opens the group's pane, which
// holds the editor with the projects that follow it, Save naming how many, the templates start screen while it has no
// flow, and Remove with a confirm. In jsdom against a fake API.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h } from "react";
import type { FlowStep, LoftFlowView } from "../src/lib/loftflow.ts";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/agents", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "MouseEvent", "KeyboardEvent", "CustomEvent", "localStorage", "getComputedStyle", "requestAnimationFrame"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });
Object.assign(globalThis, { EventSource: class { addEventListener() {} removeEventListener() {} close() {} }, ResizeObserver: class { observe() {} unobserve() {} disconnect() {} } });
Object.assign(dom.window.HTMLElement.prototype, { scrollIntoView() {} });
Object.defineProperty(dom.window.HTMLElement.prototype, "clientWidth", { get: () => 358 });
// md from a tablet up: the bar names the changes.
const matchMedia = (q: string) => ({ matches: q.includes("48rem"), media: q, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {} });
Object.assign(dom.window, { matchMedia });
Object.assign(globalThis, { matchMedia });

const agent = (id: string, name: string, role: string, group: string, project: string) => ({
  id, name, project, projects: [project], group, personality: "", prompt: "", model: "", effort: "", interval_minutes: 0, quiet_hours: [],
  allowed_tools: [], disallowed_tools: [], mcp_servers: {}, permission_mode: "", subagent_model: "", max_subagents: null, role, avatar: { svg: "" },
  status: "idle", status_text: "", session_id: null, last_run_at: null, next_run_at: null, total_cost_usd: 0, created_at: "", running: false,
});
const AGENTS = [agent("k1", "Kiln Lead", "lead", "Kiln", "api"), agent("k2", "Kiln Dev", "dev", "Kiln", "web"), agent("o1", "Solo", "dev", "", "misc")];
const FLOW: FlowStep[] = [
  { kind: "design", roles: [{ role: "designer", label: "ui" }], on: false },
  { kind: "build", roles: [{ role: "dev" }], on: true },
  { kind: "check", roles: [{ role: "qa" }, { role: "designer", label: "ui" }], on: true },
  { kind: "final_review", roles: [{ role: "code_reviewer" }], on: true },
];
const av = { svg: "<svg/>" };
const ROLES: LoftFlowView["roles"] = [
  { role: "dev", label: "Dev", agent: { id: "k2", ids: ["k2"], name: "Kiln Dev", avatar: av } },
  { role: "qa", label: "QA", agent: { id: "q", ids: ["q"], name: "Kiln QA", avatar: av } },
  { role: "security", label: "Security", agent: null },
  { role: "designer", label: "Designer", agent: null },
  { role: "code_reviewer", label: "Code reviewer", agent: { id: "r", ids: ["r"], name: "Kiln Reviewer", avatar: av } },
];
const group = (over: Partial<LoftFlowView> = {}): LoftFlowView => ({
  group: "Kiln", flow: { steps: FLOW }, default: false, roles: ROLES, lead: { id: "k1", name: "Kiln Lead", avatar: av },
  log: [{ at: "2026-12-10T10:00:00Z", by: "user", before: { steps: FLOW }, after: { steps: FLOW.slice(1) } }],
  follows: ["api", "web"], own: ["pos"], ...over,
});

// The fake API: what each call gets, and every write it saw.
let shown: LoftFlowView | null = group();
// What Needs you holds: a Lead's proposals.
let needs: object[] = [];
const writes: { method: string; url: string; body: any }[] = [];
globalThis.fetch = (async (url: string, init?: RequestInit) => {
  const method = init?.method ?? "GET";
  const json = (v: unknown, status = 200) => new Response(JSON.stringify(v), { status });
  if (url.includes("/projects/loftflow")) {
    if (method !== "GET") writes.push({ method, url, body: init?.body ? JSON.parse(init.body as string) : null });
    if (method === "PUT") return json((shown = { ...shown!, default: false, flow: { steps: JSON.parse(init!.body as string).steps } }));
    if (method === "DELETE") return json((shown = group({ default: true, log: [] })));
    return shown ? json(shown) : json({ error: "No group called Nope." }, 404);
  }
  if (url.includes("/api/needs-you")) return json({ version: 1, count: needs.length, urgent: 0, items: needs });
  if (url.endsWith("/api/agents")) return json(AGENTS);
  if (url.endsWith("/info")) return json({ platform: "macos", features: [] });
  if (url.includes("/labels")) return json({ repo: "o/x", labels: ["backend"] });
  if (url.includes("/grill")) return new Response("null");
  return json([]);
}) as typeof fetch;

let vite: ViteDevServer;
before(async () => {
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
});
after(() => vite.close());

const settle = () => act(() => new Promise((r) => setTimeout(r, 50)));
const click = (el: Element) => act(async () => void el.dispatchEvent(new dom.window.MouseEvent("click", { bubbles: true })));
const text = (el: Element) => el.textContent!.replace(/\s+/g, " ").trim();
const all = (sel: string) => [...document.body.querySelectorAll(sel)];
const button = (label: string) => all("button").find((b) => (b.getAttribute("aria-label") ?? text(b)) === label);

/** The Agents page at `url`, with a probe saying where the router is. */
async function page(url: string) {
  const { createRoot } = await import("react-dom/client");
  const { MemoryRouter, Routes, Route, useLocation } = await vite.ssrLoadModule("/test/withRouter.ts");
  const { default: AgentsPage } = await vite.ssrLoadModule("/src/pages/agents/AgentsPage.tsx");
  const { Toaster } = await vite.ssrLoadModule("/src/components/FloatingBar.tsx");
  let at = "";
  const Where = () => ((at = useLocation().pathname), null);
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  await act(async () =>
    root.render(h(MemoryRouter, { initialEntries: [url] }, h(Where), h(Toaster), h(Routes, null, ...["/agents", "/agents/:id", "/agents/groups/:group/flow", "/projects/:name/settings/:page"].map((path) => h(Route, { key: path, path, element: h(AgentsPage) }))))),
  );
  await settle();
  return { div, at: () => at, unmount: () => act(() => (root.unmount(), (document.body.innerHTML = ""))) };
}

test("each group's header has its flow button beside the fold toggle, none on Other; it opens the pane and never folds", async () => {
  shown = group();
  const { div, at, unmount } = await page("/agents/k1");
  const flow = button("Kiln's LoftFlow")!;
  assert.ok(flow, "Kiln's button");
  assert.ok(flow.className.includes("hit-44"), "a 44px hit area");
  assert.ok(flow.closest(".group\\/tip"), "with its tooltip");
  assert.equal(all("aside button").filter((b) => /LoftFlow$/.test(b.getAttribute("aria-label") ?? "")).length, 1, "none on Other");
  const toggle = all("button[aria-expanded]").find((b) => text(b) === "Kiln")!;
  assert.ok(!toggle.contains(flow) && !flow.contains(toggle), "siblings, not a button in a button");
  assert.equal(toggle.parentElement, flow.closest(".group\\/tip")!.parentElement);
  assert.ok(div.textContent!.includes("Kiln Dev"), "Kiln is open");

  await click(flow);
  await settle();
  assert.equal(at(), "/agents/groups/Kiln/flow");
  assert.equal(toggle.getAttribute("aria-expanded"), "true", "clicking it never folds the group");
  assert.ok(button("Kiln's LoftFlow")!.className.includes("bg-ink-700"), "lit while its pane is open");
  assert.ok(div.querySelector('section[aria-label="Kiln\'s LoftFlow"]'), "the pane in the chat's place");
  assert.ok(!div.querySelector("#inspector [data-testid]") && !button("Show agent settings"), "no chat or inspector beside it");
  // Folded, the button stays.
  await click(toggle);
  assert.ok(!div.textContent!.includes("Kiln Dev"));
  assert.ok(button("Kiln's LoftFlow"), "always visible");
  await click(toggle);
  await unmount();
});

test("the pane: its head with no Edit/Live, the projects that follow it as links and those with their own, a role the group lacks, Save for N projects", async () => {
  shown = group();
  writes.length = 0;
  const { div, at, unmount } = await page("/agents/groups/Kiln/flow");
  const pane = div.querySelector('section[aria-label="Kiln\'s LoftFlow"]')!;
  assert.equal(text(pane.querySelector("h2")!), "Kiln · LoftFlow");
  assert.match(text(pane), /How every ticket travels in Kiln's Deliveries\. Tap anything to change it\./);
  assert.ok(!button("Edit") && !button("Live"), "no Edit/Live switch");
  assert.equal(text(div.querySelector("[data-followers]")!), "2 projects follow it: api, web. pos has its own flow.");
  const links = [...div.querySelectorAll("[data-followers] a")].map((a) => a.getAttribute("href"));
  assert.deepEqual(links, ["/projects/api/settings/team", "/projects/web/settings/team", "/projects/pos/settings/team"]);
  assert.match(text(pane), /No Designer in Kiln: a project's Designer steps in when it has one\./);
  assert.ok(pane.querySelector("textarea"), "the group has a Lead: Describe a change");
  assert.doesNotMatch(text(pane), /Made from the Ticket reviewers setting/, "a group's Changes start from a template");

  // An edit is a draft; Save names the projects it reaches and writes the group's flow.
  await click(div.querySelector('[data-pick="check:0:qa"]')!);
  await click(button("Remove from Check")!);
  assert.ok(button("Save for 2 projects"), "Save for 2 projects");
  await click(button("Save for 2 projects")!);
  await settle();
  assert.deepEqual(writes.map((w) => [w.method, w.body?.group]), [["PUT", "Kiln"]]);
  assert.deepEqual(writes[0].body.steps[2].roles, [{ role: "designer", label: "ui" }]);
  assert.ok(!button("Save for 2 projects"), "saved: the bar goes");

  // A project's link goes to its settings.
  await click(div.querySelector('[data-followers] a[href="/projects/web/settings/team"]')!);
  assert.equal(at(), "/projects/web/settings/team");
  await unmount();
});

test("one project following reads in the singular; none follows it; no Lead hides Describe a change", async () => {
  shown = group({ follows: ["api"], own: [], lead: null });
  let p = await page("/agents/groups/Kiln/flow");
  assert.equal(text(p.div.querySelector("[data-followers]")!), "1 project follows it: api.");
  assert.ok(!p.div.querySelector("textarea") && !/no Lead/.test(text(p.div)), "no box at all");
  await click(p.div.querySelector('[data-pick="check:0:qa"]')!);
  await click(button("Remove from Check")!);
  assert.ok(button("Save for 1 project"));
  await p.unmount();

  shown = group({ follows: [], own: ["pos", "web"] });
  p = await page("/agents/groups/Kiln/flow");
  assert.equal(text(p.div.querySelector("[data-followers]")!), "No project follows it yet. pos, web have their own flow.");
  await click(p.div.querySelector('[data-pick="check:0:qa"]')!);
  await click(button("Remove from Check")!);
  assert.ok(button("Save"), "plain Save with none");
  await p.unmount();
});

test("no flow yet: the templates start screen with its line, no Remove; a template is a draft until Save", async () => {
  shown = group({ default: true, log: [] });
  writes.length = 0;
  const { div, unmount } = await page("/agents/groups/Kiln/flow");
  assert.match(text(div.querySelector("[data-start]")!), /^Kiln's projects run their own flow or Loft's default until you save one\.How should tickets travel\?/);
  assert.ok(!button("Remove Kiln's flow"), "nothing to remove");
  await click(all("[data-start] button[aria-pressed]")[0]);
  assert.equal(writes.length, 0, "nothing saved on a pick");
  await click(button("Save for 2 projects")!);
  // pos has its own flow: the first save asks about it (#1188), and keeps it unticked.
  await click(all('[role="dialog"] button').find((b) => text(b) === "Save for 2 projects")!);
  await settle();
  assert.deepEqual(writes.map((w) => [w.method, w.body.follow]), [["PUT", []]]);
  assert.ok(button("Remove Kiln's flow"), "saved: it can go");
  await unmount();
});

test("no flow yet, served Loft's default: picking Careful (the default's shape) is a draft Save writes", async () => {
  const { TEMPLATES } = await vite.ssrLoadModule("/src/lib/loftflow.ts");
  const careful = TEMPLATES.find((t: { name: string }) => t.name === "Careful").steps;
  shown = group({ default: true, log: [], flow: { steps: careful }, own: [] });
  writes.length = 0;
  const { unmount } = await page("/agents/groups/Kiln/flow");
  await click(all("[data-start] button[aria-pressed]").find((b) => text(b).includes("Careful"))!);
  await click(button("Save for 2 projects")!);
  await settle();
  assert.deepEqual(writes.map((w) => [w.method, w.body.steps]), [["PUT", careful]]);
  assert.ok(button("Remove Kiln's flow"), "the group has a flow now");
  await unmount();
});

test("Remove isn't offered while a draft is open: it would drop it", async () => {
  shown = group();
  const { div, unmount } = await page("/agents/groups/Kiln/flow");
  await click(div.querySelector('[data-pick="check:0:qa"]')!);
  await click(button("Remove from Check")!);
  assert.ok(button("Save for 2 projects"), "a draft");
  assert.ok(!button("Remove Kiln's flow"));
  await click(button("Discard")!);
  assert.ok(button("Remove Kiln's flow"), "back once it's gone");
  await unmount();
});

test("Remove at the foot of Changes asks, Cancel keeps it, Remove flow removes it and shows the start screen", async () => {
  shown = group();
  writes.length = 0;
  const { div, unmount } = await page("/agents/groups/Kiln/flow");
  const remove = button("Remove Kiln's flow")!;
  const changes = all(".eyebrow").find((e) => text(e) === "Changes")!.parentElement!;
  assert.ok(changes.compareDocumentPosition(remove) & dom.window.Node.DOCUMENT_POSITION_FOLLOWING, "after Changes");
  assert.ok(remove.className.includes("text-bad"));
  await click(remove);
  const dialog = document.querySelector('[role="dialog"]')!;
  assert.match(text(dialog), /Remove Kiln's flow\?Its 2 projects go back to Loft's default flow\. Projects with their own flow keep it\./);
  await click(button("Cancel")!);
  assert.equal(writes.length, 0);
  await click(button("Remove Kiln's flow")!);
  await click(button("Remove flow")!);
  await settle();
  assert.deepEqual(writes.map((w) => [w.method, w.url]), [["DELETE", "/api/projects/loftflow?group=Kiln"]]);
  assert.ok(!document.querySelector('[role="dialog"]'), "the confirm closes");
  assert.match(text(div.querySelector("[data-start]")!), /^Kiln's projects run their own flow or Loft's default/);
  await unmount();
});

test("a group's waiting proposal shows in its pane as a project's does: the banner with the group and its reach, the graph marked and read-only (#1189)", async () => {
  shown = group();
  writes.length = 0;
  const proposed: FlowStep[] = [FLOW[1], { kind: "check", roles: [{ role: "qa" }, { role: "security" }], on: true }, FLOW[3]];
  const proposal = (id: number, over: object) => ({
    id: `loftflow:${id}`, type: "loftflow", urgency: 2, title: "Security on every ticket", reason: "", text: "Kiln ships payments.", agent: { id: "k1", name: "Kiln Lead" }, project: null,
    loftflow: { id, project: "", now: { steps: FLOW }, proposed: { steps: proposed }, stale: false, roles: ROLES, lead_avatar: av, ...over },
  });
  // A project's proposal and another group's never show here.
  needs = [proposal(8, { project: "api", group: undefined }), proposal(9, { group: "Oak", projects: 1 }), proposal(7, { group: "Kiln", projects: 2 })];
  const { div, unmount } = await page("/agents/groups/Kiln/flow");
  const banner = div.querySelector("[data-loftflow-proposal]")!;
  assert.ok(banner, "the banner above the graph");
  assert.equal(text(banner), "Kiln LeadLoftFlow change · KilnSecurity on every ticketFor Kiln's 2 projectsKiln ships payments.ApproveReject");
  assert.equal(div.querySelector("[data-pick]"), null, "the graph is read-only");
  const marks = all('ol[aria-label="LoftFlow"] [role="group"], ol[aria-label="LoftFlow"] ul').map((g) => g.getAttribute("aria-label"));
  assert.ok(marks.includes("Security, no one on the team, skipped, new"), marks.join(" | "));
  assert.ok(marks.some((m) => /Designer.*removed/.test(m!)), marks.join(" | "));

  // Approve decides it here; the pane reloads with nothing waiting.
  needs = [];
  await click(button("Approve")!);
  await settle();
  assert.deepEqual(writes.map((w) => [w.method, w.url, w.body]), [["POST", "/api/projects/loftflow/proposals/7", { decision: "approve" }]]);
  assert.equal(div.querySelector("[data-loftflow-proposal]"), null);
  await unmount();
});

test("Describe a change in the group's pane goes to the group's Lead, named in its hint", async () => {
  shown = group();
  writes.length = 0;
  const { div, unmount } = await page("/agents/groups/Kiln/flow");
  assert.match(text(div), /Kiln Lead drafts it\. Nothing changes until you approve it\./);
  const box = div.querySelector("textarea")!;
  await act(async () => {
    Object.getOwnPropertyDescriptor(dom.window.HTMLTextAreaElement.prototype, "value")!.set!.call(box, "Security only on payment tickets");
    box.dispatchEvent(new dom.window.Event("input", { bubbles: true }));
  });
  await click(button("Draft my flow")!);
  await settle();
  assert.deepEqual(writes.map((w) => [w.method, w.url, w.body]), [["POST", "/api/projects/loftflow/draft", { group: "Kiln", text: "Security only on payment tickets" }]]);
  await unmount();
});

test("an unknown group in the URL: the pane's empty state", async () => {
  shown = null;
  const { div, unmount } = await page("/agents/groups/Nope/flow");
  assert.match(text(div), /No group called Nope\./);
  assert.doesNotMatch(text(div), /Couldn't load/);
  await unmount();
});

test("a removed flow reads as one line in Changes", async () => {
  const { changeLine } = await vite.ssrLoadModule("/src/lib/loftflow.ts");
  assert.equal(changeLine({ at: "", by: "user", before: { steps: FLOW }, after: null }), "You removed the flow");
});

test("on a phone the open agent's group flow button sits in the line under the chat header; none for an agent with no group", async () => {
  shown = group();
  let p = await page("/agents/k2");
  const line = p.div.querySelector('[data-testid="phone-agent-counts"]')!;
  const flow = line.querySelector('button[aria-label="Kiln\'s LoftFlow"]')!;
  assert.ok(flow, "beside the Live view link");
  assert.ok(flow.className.includes("hit-44"));
  await click(flow);
  await settle();
  assert.equal(p.at(), "/agents/groups/Kiln/flow");
  await p.unmount();

  p = await page("/agents/o1");
  assert.equal(p.div.querySelector('[data-testid="phone-agent-counts"] button[aria-label$="LoftFlow"]'), null);
  await p.unmount();
});

test("the phone pane's Back goes back, or to /agents when the pane was opened first (a link in a new tab)", async () => {
  shown = group();
  let p = await page("/agents/groups/Kiln/flow");
  await click(button("Back")!);
  await settle();
  assert.equal(p.at(), "/agents", "nothing to go back to");
  await p.unmount();

  p = await page("/agents/k2");
  await click(p.div.querySelector('[data-testid="phone-agent-counts"] button[aria-label="Kiln\'s LoftFlow"]')!);
  await settle();
  await click(button("Back")!);
  await settle();
  assert.equal(p.at(), "/agents/k2", "back to the chat it came from");
  await p.unmount();
});
