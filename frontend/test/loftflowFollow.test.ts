// Following a group's LoftFlow in Project settings (#1188): a project with no flow of its own shows its group's,
// read-only, with Edit <group>'s flow and Change for this project only; one with its own flow can go back to its
// group's. The group's first Save asks about its projects with their own flow, and its templates can copy one of
// theirs. In jsdom against a fake API.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h } from "react";
import type { FlowStep, LoftFlowView } from "../src/lib/loftflow.ts";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "MouseEvent", "KeyboardEvent", "CustomEvent", "localStorage", "getComputedStyle", "requestAnimationFrame"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });
Object.assign(globalThis, { EventSource: class { addEventListener() {} removeEventListener() {} close() {} }, ResizeObserver: class { observe() {} unobserve() {} disconnect() {} } });
Object.assign(dom.window.HTMLElement.prototype, { scrollIntoView() {} });
Object.defineProperty(dom.window.HTMLElement.prototype, "clientWidth", { get: () => 358 });
const matchMedia = (q: string) => ({ matches: q.includes("48rem"), media: q, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {} });
Object.assign(dom.window, { matchMedia });
Object.assign(globalThis, { matchMedia });

const KILN: FlowStep[] = [
  { kind: "design", roles: [{ role: "designer", label: "ui" }], on: false },
  { kind: "build", roles: [{ role: "dev" }], on: true },
  { kind: "check", roles: [{ role: "qa" }, { role: "security" }], on: true },
  { kind: "final_review", roles: [{ role: "code_reviewer" }], on: true },
];
const LOFT: FlowStep[] = [KILN[1], { kind: "check", roles: [{ role: "qa" }], on: true }];
const OWN: FlowStep[] = [KILN[0], KILN[1], { kind: "check", roles: [{ role: "security" }], on: true }];
const av = { svg: "<svg/>" };
const ROLES: LoftFlowView["roles"] = [
  { role: "dev", label: "Dev", agent: { id: "d", ids: ["d"], name: "Kiln Dev", avatar: av } },
  { role: "qa", label: "QA", agent: { id: "q", ids: ["q"], name: "Kiln QA", avatar: av } },
  { role: "security", label: "Security", agent: { id: "s", ids: ["s"], name: "Kiln Security", avatar: av } },
  { role: "designer", label: "Designer", agent: null },
  { role: "code_reviewer", label: "Code reviewer", agent: { id: "r", ids: ["r"], name: "Kiln Reviewer", avatar: av } },
];
/** pos, following Kiln's flow. */
const following = (over: Partial<LoftFlowView> = {}): LoftFlowView => ({
  project: "pos", flow: { steps: KILN }, default: true, own_flow: false, group_flows: [{ group: "Kiln", flow: { steps: KILN } }], log: [], roles: ROLES, lead: null, ...over,
});
const ownFlow = (over: Partial<LoftFlowView> = {}): LoftFlowView => following({ flow: { steps: OWN }, default: false, own_flow: true, ...over });
const kiln = (over: Partial<LoftFlowView> = {}): LoftFlowView => ({
  group: "Kiln", flow: { steps: KILN }, default: true, roles: ROLES, lead: null, log: [], follows: ["coupon", "giftcard"], own: ["api", "web"], ...over,
});

// The fake API: the project's view, the group's, every project's own flow for Copy from a project, and every write.
let proj = following();
let grp = kiln();
const writes: { method: string; url: string; body: any }[] = [];
globalThis.fetch = (async (url: string, init?: RequestInit) => {
  const method = init?.method ?? "GET";
  const json = (v: unknown) => new Response(JSON.stringify(v), { status: 200 });
  if (url.includes("/projects/loftflow")) {
    const body = init?.body ? JSON.parse(init.body as string) : null;
    if (method !== "GET") writes.push({ method, url, body });
    if (url.includes("group=") || body?.group) return json(method === "PUT" ? (grp = { ...grp, default: false, flow: { steps: body.steps } }) : grp);
    if (method === "PUT") return json((proj = ownFlow({ flow: { steps: body.steps }, group_flows: proj.group_flows })));
    if (method === "DELETE") return json((proj = following()));
    if (url.includes("project=api")) return json(ownFlow({ project: "api", flow: { steps: LOFT } }));
    return json(proj);
  }
  // Live lists the agents.
  if (url.endsWith("/api/agents")) return json([]);
  return json({ items: [] });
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
const button = (label: string) => all("button, a").find((b) => (b.getAttribute("aria-label") ?? text(b)) === label);
const dialog = () => document.querySelector('[role="dialog"]');
const bar = () => all("button").find((b) => text(b) === "Discard");

/** The card for `project`, or the group's pane for `group`, with a probe saying where the router is. */
async function card(props: { project?: string; group?: string }) {
  const { createRoot } = await import("react-dom/client");
  const { MemoryRouter, Routes, Route, useLocation } = await vite.ssrLoadModule("/test/withRouter.ts");
  const { LoftFlowCard } = await vite.ssrLoadModule("/src/components/LoftFlowCard.tsx");
  let at = "";
  const Where = () => ((at = useLocation().pathname), null);
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  await act(async () => root.render(h(MemoryRouter, { initialEntries: ["/"] }, h(Where), h(Routes, null, h(Route, { path: "*", element: h(LoftFlowCard, props) })))));
  await settle();
  return { div, at: () => at, unmount: () => act(() => (root.unmount(), (document.body.innerHTML = ""))) };
}

test("a following project's card says so, is read-only, and Edit Kiln's flow opens the group's pane", async () => {
  proj = following();
  writes.length = 0;
  const { div, at, unmount } = await card({ project: "pos" });
  assert.match(text(div.querySelector("section")!), /^LoftFlowFollows Kiln's flow\./);
  assert.doesNotMatch(text(div), /How every ticket travels on this project/);
  assert.ok(button("Flow") && button("Live") && !button("Edit"), "Flow | Live");
  assert.ok(!button("Templates") && !all("button").some((b) => /Add a check/.test(text(b))), "no template button, no add buttons");
  assert.equal(div.querySelector("[data-start]"), null, "no templates start screen");
  assert.doesNotMatch(text(div), /Changes|Made from the Ticket reviewers setting/, "nothing of its own to list");
  assert.equal(text(div.querySelector("[data-plain-foot]")!), "This project follows Kiln's flow. Edit it for every Kiln project, or change it for this project only.");
  // Nodes don't open a panel.
  assert.equal(div.querySelectorAll("[data-pick]").length, 0, "nothing to tap");
  assert.match(text(div), /QATests it like a userSecurityLooks for holes/, "Kiln's flow drawn");
  // The Design step's ghost keeps its words, without the switch: it's no control here.
  assert.match(text(div), /DesignerOff · no mockups/);
  assert.equal(div.querySelectorAll(".after\\:rounded-full").length, 0, "no switch on the read-only graph");
  await click(button("Edit Kiln's flow")!);
  assert.equal(at(), "/agents/groups/Kiln/flow");
  await unmount();
});

test("Change for this project only starts a draft copied from Kiln's: Discard goes back to following, Save gives it its own", async () => {
  proj = following();
  writes.length = 0;
  const { div, unmount } = await card({ project: "pos" });
  await click(button("Change for this project only")!);
  assert.ok(bar(), "the draft bar shows");
  assert.match(text(document.body), /Unsaved changes · Copied Kiln's flow/);
  assert.match(text(div), /How every ticket travels on this project\. Tap anything to change it\./, "editable");
  assert.ok(button("Edit") && !button("Change for this project only"));
  await click(bar()!);
  assert.match(text(div), /Follows Kiln's flow\./, "Discard: following again");
  assert.equal(writes.length, 0);

  await click(button("Change for this project only")!);
  await click(button("Save")!);
  await settle();
  assert.deepEqual(writes.map((w) => [w.method, w.body.project, w.body.steps]), [["PUT", "pos", KILN]]);
  assert.ok(!bar(), "saved");
  assert.equal(text(div.querySelector("[data-own-flow]")!), "This project has its own flow.Use Kiln's flow");
  await unmount();
});

test("its own flow: the quiet line, and Use Kiln's flow removes it after the confirm", async () => {
  proj = ownFlow();
  writes.length = 0;
  const { div, unmount } = await card({ project: "pos" });
  assert.match(text(div), /How every ticket travels on this project\. Tap anything to change it\./);
  assert.ok(button("Edit") && button("Live"));
  assert.ok(div.querySelector("[data-own-flow]")!.className.includes("text-fg-2"));
  await click(button("Use Kiln's flow")!);
  assert.equal(text(dialog()!), "Use Kiln's flow on pos?Its own flow is removed.CancelUse Kiln's flow");
  await click(all("[role=dialog] button").find((b) => text(b) === "Cancel")!);
  assert.equal(writes.length, 0);
  await click(button("Use Kiln's flow")!);
  await click(all("[role=dialog] button").find((b) => text(b) === "Use Kiln's flow")!);
  await settle();
  assert.deepEqual(writes.map((w) => [w.method, w.url]), [["DELETE", "/api/projects/loftflow?project=pos"]]);
  assert.equal(dialog(), null);
  assert.match(text(div), /Follows Kiln's flow\./, "it follows again");
  await unmount();
});

test("Use Kiln's flow isn't offered while a draft is open: it would drop it", async () => {
  proj = ownFlow();
  const { div, unmount } = await card({ project: "pos" });
  await click(div.querySelector('[data-pick="check:0:security"]')!);
  await click(button("Remove from Check")!);
  assert.ok(bar(), "a draft");
  assert.ok(!button("Use Kiln's flow"));
  await click(bar()!);
  assert.ok(button("Use Kiln's flow"), "back once it's gone");
  await unmount();
});

test("Live draws the flow of the group the switch shows", async () => {
  proj = following({ group_flows: [{ group: "Kiln", flow: { steps: KILN } }, { group: "Loft", flow: { steps: LOFT } }] });
  const { div, unmount } = await card({ project: "pos" });
  const graph = () => text(div.querySelector('ol[aria-label="LoftFlow"]')!);
  await click(button("Live")!);
  await settle();
  assert.match(graph(), /Security.*Reads the whole change/, "Kiln's: Security and its Code Review");
  await click(button("Flow")!);
  await click(button("Loft")!);
  await click(button("Live")!);
  await settle();
  assert.doesNotMatch(graph(), /Security|Reads the whole change/, "Loft's: QA only, no Code Review");
  await unmount();
});

test("no group flow: the card is unchanged", async () => {
  proj = ownFlow({ group_flows: [] });
  const { div, unmount } = await card({ project: "pos" });
  assert.equal(div.querySelector("[data-own-flow]"), null);
  assert.ok(!button("Use Kiln's flow") && !button("Change for this project only") && button("Edit"));
  await unmount();
});

test("two groups with a flow: Follows its team's flow, and a switch picks whose flow is drawn", async () => {
  proj = following({ group_flows: [{ group: "Kiln", flow: { steps: KILN } }, { group: "Loft", flow: { steps: LOFT } }] });
  const { div, unmount } = await card({ project: "pos" });
  assert.match(text(div), /Follows its team's flow\./);
  assert.ok(button("Edit Kiln's flow") && /Code reviewer/.test(text(div)), "Kiln's drawn");
  await click(button("Loft")!);
  assert.ok(button("Edit Loft's flow") && !button("Edit Kiln's flow"));
  assert.doesNotMatch(text(div), /Reads the whole change/, "Loft's flow drawn: no Code Review");
  assert.equal(button("Loft")!.getAttribute("aria-pressed"), "true");
  assert.match(text(div.querySelector("[data-plain-foot]")!), /^This project follows its team's flow\. Edit it for every Loft project/);
  // Change for this project only copies Loft's: Save says so.
  writes.length = 0;
  await click(button("Change for this project only")!);
  await click(button("Save")!);
  await settle();
  assert.deepEqual(writes.map((w) => [w.body.steps, w.body.from]), [[LOFT, "Loft"]]);
  // Its own flow now: going back names both teams' flows.
  await click(button("Use its team's flow")!);
  assert.equal(text(dialog()!), "Use its team's flow on pos?Its own flow is removed. Each team's Deliveries run its own team's flow: Kiln's or Loft's.CancelUse its team's flow");
  await unmount();
});

test("the group's first Save asks about its projects with their own flow, and changes only the ticked ones", async () => {
  grp = kiln();
  writes.length = 0;
  const { unmount } = await card({ group: "Kiln" });
  await click(all("[data-start] button[aria-pressed]")[0]);
  await click(button("Save for 2 projects")!);
  assert.equal(writes.length, 0, "nothing saved yet");
  const d = dialog()!;
  assert.match(text(d), /^Save Kiln's flow\?2 projects start following it\. api and web have their own flow\. Make them follow Kiln's too\?/);
  assert.deepEqual([...d.querySelectorAll("p .font-medium")].map(text), ["api", "web"], "the names in bold");
  const rows = [...d.querySelectorAll("label")];
  assert.deepEqual(rows.map(text), ["apikeeps its own flow", "webkeeps its own flow"]);
  assert.ok(rows.every((r) => !(r.querySelector("input") as HTMLInputElement).checked), "empty at first");
  await click(rows[1].querySelector("input")!);
  assert.equal(text(rows[1]), "webits own flow is removed");
  assert.ok(all("[role=dialog] button").some((b) => text(b) === "Save for 3 projects"));
  await click(all("[role=dialog] button").find((b) => text(b) === "Save for 3 projects")!);
  await settle();
  assert.deepEqual(writes.map((w) => [w.method, w.body.group, w.body.follow]), [["PUT", "Kiln", ["web"]]]);
  assert.equal(dialog(), null);
  await unmount();

  // With no project of its own there is no dialog: Save saves.
  grp = kiln({ own: [] });
  writes.length = 0;
  const p = await card({ group: "Kiln" });
  await click(all("[data-start] button[aria-pressed]")[0]);
  await click(button("Save for 2 projects")!);
  await settle();
  assert.equal(dialog(), null);
  assert.deepEqual(writes.map((w) => [w.method, w.body.follow]), [["PUT", []]]);
  await p.unmount();
});

test("Copy from a project fills the group's draft, asking only over unsaved hand edits; hidden with none", async () => {
  grp = kiln({ default: false });
  writes.length = 0;
  const { div, unmount } = await card({ group: "Kiln" });
  await click(button("Templates")!);
  const copy = div.querySelector("[data-copy-from]")!;
  assert.ok(div.querySelector("[data-start]")!.contains(copy), "after the templates");
  await click(button("Copy from a project")!);
  assert.deepEqual(all("[role=menuitem]").map(text), ["api", "web"]);
  await click(all("[role=menuitem]")[0]);
  await settle();
  assert.match(text(document.body), /Unsaved changes · Copied api's flow/);
  assert.ok(div.querySelector('[data-pick="check:0:qa"]') && !div.querySelector('[data-pick="check:0:security"]'), "api's flow drawn");
  assert.equal(writes.length, 0, "a draft until Save");

  await unmount();

  // Over a hand edit it asks first.
  const q = await card({ group: "Kiln" });
  await click(q.div.querySelector('[data-pick="check:0:security"]')!);
  await click(button("Remove from Check")!);
  await click(button("Templates")!);
  await click(button("Copy from a project")!);
  await click(all("[role=menuitem]")[0]);
  await settle();
  assert.equal(text(dialog()!), "Use api's flow?It replaces your unsaved changes.CancelUse api's flow");
  await click(all("[role=dialog] button").find((b) => text(b) === "Use api's flow")!);
  assert.match(text(document.body), /Unsaved changes · Copied api's flow/);
  await q.unmount();

  grp = kiln({ default: false, own: [] });
  const p = await card({ group: "Kiln" });
  await click(button("Templates")!);
  assert.equal(p.div.querySelector("[data-copy-from]"), null);
  await p.unmount();
});

test("Changes say when a project got its own flow from its group's and went back to it", async () => {
  const { changeLine } = await vite.ssrLoadModule("/src/lib/loftflow.ts");
  assert.equal(changeLine({ at: "", by: "user", before: { steps: KILN }, after: null, note: "Kiln" }), "You made it follow Kiln's flow");
  assert.equal(changeLine({ at: "", by: "user", before: { steps: KILN }, after: { steps: KILN }, note: "Kiln" }), "You gave it its own flow, from Kiln's");
  assert.equal(changeLine({ at: "", by: "user", before: { steps: KILN }, after: { steps: KILN.slice(0, 3) }, note: "Kiln" }), "You gave it its own flow, from Kiln's, and removed the Code Review");
});
