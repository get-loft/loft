// The LoftFlow editor in Project settings (#990, #1032): its list operations keep the fixed shape, each change reads as
// one log line, a proposal's marks come from the two flows, and the card (in jsdom, `api` stubbed) draws the agent graph,
// saves every edit from a node's panel or an edge at once, offers Undo and puts back a failed one.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h, type ReactNode } from "react";
import {
  addCheckStep, addFinalReview, addRole, changeLine, describeChange, labelWords, missingRoles, moveStep, proposalRows, removeRole, removeStep, setDesign, setLabel,
  type FlowStep, type LoftFlowView,
} from "../src/lib/loftflow.ts";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/projects/loft", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "MouseEvent", "KeyboardEvent"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });

const DEFAULT: FlowStep[] = [
  { kind: "design", roles: [{ role: "designer", label: "ui" }], on: false },
  { kind: "build", roles: [{ role: "dev" }], on: true },
  { kind: "check", roles: [{ role: "qa" }, { role: "security" }, { role: "designer", label: "ui" }], on: true },
  { kind: "final_review", roles: [{ role: "code_reviewer" }], on: true },
];
const kinds = (s: FlowStep[]) => s.map((x) => (x.kind === "check" ? x.roles.map((r) => r.role).join("+") : x.kind));

test("a check step is added after the others and before the Code Review, with the role picked", () => {
  const two = addCheckStep(DEFAULT, "security");
  assert.deepEqual(kinds(two), ["design", "build", "qa+security+designer", "security", "final_review"]);
  assert.deepEqual(kinds(addCheckStep(removeStep(DEFAULT, 3), "qa")), ["design", "build", "qa+security+designer", "qa"], "no Code Review: last");
});

test("check steps move among themselves only, never past the Build or the Code Review", () => {
  const two = addCheckStep(DEFAULT, "security");
  assert.deepEqual(kinds(moveStep(two, 3, 2)), ["design", "build", "security", "qa+security+designer", "final_review"]);
  assert.deepEqual(kinds(moveStep(two, 2, 0)), kinds(two), "clamped after the Build");
  assert.deepEqual(kinds(moveStep(two, 3, 9)), kinds(two), "clamped before the Code Review");
  assert.equal(moveStep(two, 1, 3), two, "the Build doesn't move");
});

test("steps and roles come and go; a step's last role takes the step with it", () => {
  assert.deepEqual(kinds(removeStep(DEFAULT, 3)), ["design", "build", "qa+security+designer"], "the Code Review can go");
  assert.equal(removeStep(DEFAULT, 1), DEFAULT, "the Build stays");
  assert.equal(removeStep(DEFAULT, 0), DEFAULT, "the Design step stays: it's switched off instead");
  assert.deepEqual(kinds(addFinalReview(removeStep(DEFAULT, 3))), kinds(DEFAULT));
  assert.equal(addFinalReview(DEFAULT), DEFAULT, "only one Code Review");
  const one = removeRole(removeRole(DEFAULT, 2, "qa"), 2, "designer");
  assert.deepEqual(kinds(one), ["design", "build", "security", "final_review"]);
  assert.deepEqual(kinds(removeRole(one, 2, "security")), ["design", "build", "final_review"]);
  assert.equal(removeRole(DEFAULT, 1, "dev"), DEFAULT, "the Build keeps its Dev");
  assert.deepEqual(kinds(addRole(one, 2, "code_reviewer")), ["design", "build", "security+code_reviewer", "final_review"]);
  assert.equal(addRole(one, 2, "security")[2].roles.length, 1, "a role is once in a step");
  assert.deepEqual(missingRoles(DEFAULT[2]), ["code_reviewer"]);
  assert.deepEqual(missingRoles(null), ["qa", "security", "designer", "code_reviewer"]);
});

test("a label is set on one role of one step, and cleared", () => {
  const set = setLabel(DEFAULT, 2, "qa", "backend");
  assert.deepEqual(set[2].roles, [{ role: "qa", label: "backend" }, { role: "security" }, { role: "designer", label: "ui" }]);
  assert.deepEqual(setLabel(set, 2, "designer", null)[2].roles[2], { role: "designer" });
  assert.equal(setDesign(DEFAULT, true)[0].on, true);
});

test("each change reads as one line of the log", () => {
  const name = (r: string) => ({ qa: "QA", security: "Security", designer: "Designer", code_reviewer: "Code reviewer" })[r] ?? r;
  const say = (after: FlowStep[], before = DEFAULT) => describeChange(before, after, name);
  const reversed = DEFAULT.map((s) => (s.kind === "check" ? { ...s, roles: [...s.roles].reverse() } : s));
  assert.equal(say(reversed), "changed the LoftFlow", "same roles, new order");
  assert.equal(say(removeRole(DEFAULT, 2, "qa")), "removed QA from Check");
  assert.equal(say(DEFAULT, removeRole(DEFAULT, 2, "designer")), "added Designer to Check");
  assert.equal(say(setDesign(DEFAULT, true)), "turned the Design step on");
  assert.equal(say(removeStep(DEFAULT, 3)), "removed the Code Review");
  assert.equal(say(addFinalReview(removeStep(DEFAULT, 3)), removeStep(DEFAULT, 3)), "added the Code Review");
  const two = addCheckStep(DEFAULT, "security");
  assert.equal(say(two), "added a check step with Security");
  assert.equal(say(DEFAULT, two), "removed the check step with Security");
  assert.equal(say(moveStep(two, 3, 2), two), "reordered the check steps");
  assert.equal(say(setLabel(DEFAULT, 2, "qa", "backend")), "put QA in Check only on backend tickets");
  assert.equal(say(DEFAULT, setLabel(DEFAULT, 2, "qa", "backend")), "put QA in Check on every ticket");
  assert.equal(changeLine({ at: "", by: "user", before: { steps: DEFAULT }, after: { steps: removeStep(DEFAULT, 3) } }), "You removed the Code Review");
  const lead = { at: "", by: "lead", note: "Security fails often.", before: { steps: DEFAULT }, after: { steps: removeStep(DEFAULT, 3) } };
  assert.equal(changeLine(lead), `Lead's proposal, approved by you: "Security fails often."`);
});

test("a proposal's nodes are marked against the flow now: New, Changed, Removed, and a dropped step kept as Removed", () => {
  const marks = (now: FlowStep[], proposed: FlowStep[]) => proposalRows(now, proposed).map((r) => [r.kind, r.nodes.map((n) => `${n.role}${n.mark ? `:${n.mark}` : ""}`).join(" ")]);
  // Design on, QA labelled, Security gone, a second check step and no Code Review.
  const proposed = addCheckStep(removeStep(removeRole(setLabel(setDesign(DEFAULT, true), 2, "qa", "backend"), 2, "security"), 3), "code_reviewer");
  assert.deepEqual(marks(DEFAULT, proposed), [
    ["design", "designer:new"],
    ["build", "dev"],
    ["check", "qa:changed designer security:removed"],
    ["check", "code_reviewer:new"],
    ["final_review", "code_reviewer:removed"],
  ]);
  assert.deepEqual(marks(proposed, DEFAULT).map((r) => r[1]), ["designer:removed", "dev", "qa:changed security:new designer", "code_reviewer:removed", "code_reviewer:new"], "a dropped check step sits before the Code Review");
  assert.ok(proposalRows(proposed, DEFAULT).filter((r) => r.nodes.every((n) => n.mark === "removed")).every((r) => r.step === -1 || r.kind === "design"), "a removed step can't be edited");
  assert.equal(labelWords("ui"), "UI tickets only");
  assert.equal(labelWords("backend"), "Backend tickets only");
});

// The card, rendered.
let vite: ViteDevServer;
let api: any;
let LoftFlowCard: (p: { project: string }) => ReactNode;
let Toaster: () => ReactNode;
let MemoryRouter: any;
let createRoot: typeof import("react-dom/client").createRoot;
before(async () => {
  ({ createRoot } = await import("react-dom/client"));
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
  ({ api } = await vite.ssrLoadModule("/src/lib/api.ts"));
  ({ LoftFlowCard } = await vite.ssrLoadModule("/src/components/LoftFlowCard.tsx"));
  ({ Toaster } = await vite.ssrLoadModule("/src/components/FloatingBar.tsx"));
  ({ MemoryRouter } = await vite.ssrLoadModule("/test/withRouter.ts"));
});
after(() => vite.close());

function later<T>() {
  let resolve!: (v: T) => void, reject!: (e: Error) => void;
  const promise = new Promise<T>((res, rej) => ((resolve = res), (reject = rej)));
  return { promise, resolve, reject };
}
const ROLES: LoftFlowView["roles"] = [
  { role: "dev", label: "Dev", agent: { id: "d", name: "Forge", avatar: { svg: "<svg/>" } } },
  { role: "qa", label: "QA", agent: { id: "q", name: "Probe", avatar: { svg: "<svg/>" } } },
  { role: "security", label: "Security", agent: null },
  { role: "designer", label: "Designer", agent: null },
  { role: "code_reviewer", label: "Code reviewer", agent: null },
];
const view = (steps: FlowStep[], log: LoftFlowView["log"] = []): LoftFlowView => ({ project: "loft", flow: { steps }, default: log.length === 0, log, roles: ROLES });

async function render(el: ReactNode) {
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  await act(async () => root.render(h(MemoryRouter, null, h("div", null, el, h(Toaster)))));
  return { div, unmount: () => act(() => (root.unmount(), div.remove())) };
}
const all = (sel: string) => [...document.body.querySelectorAll(sel)];
const button = (label: string) => all("button").find((b) => (b.getAttribute("aria-label") ?? b.textContent!.trim()) === label)!;
const node = (label: string) => all("[data-node]").find((b) => b.getAttribute("aria-label")?.startsWith(`${label},`))!;
const click = (el: Element) => act(async () => void el.dispatchEvent(new MouseEvent("click", { bubbles: true })));
const text = (el: Element) => el.textContent!.replace(/\s+/g, " ");
const panel = () => document.body.querySelector('[role="dialog"]');
// Each row of the graph: its kind and its nodes' text, a frame's eyebrow and an edge's words first.
const rows = (div: Element) => [...div.querySelectorAll('ol[aria-label="LoftFlow"] > li')].map((li) => `${li.getAttribute("data-kind")}: ${text(li)}`);
const noProposal = () => (api.needsYouList = async () => ({ items: [] }));

test("the card draws the flow as the agent graph: skeletons first, Try again after a failed load, then a node per role, the check frame, edge words and the fail loop", async () => {
  noProposal();
  let load = later<LoftFlowView>();
  api.loftflow = () => load.promise;
  const { div, unmount } = await render(h(LoftFlowCard, { project: "loft" }));
  assert.equal(div.querySelectorAll('[aria-label="Loading the LoftFlow"] .skeleton').length, 3, "a skeleton canvas");
  await act(async () => load.reject(new Error("the server didn't answer")));
  assert.match(text(div), /Couldn't load the LoftFlow: the server didn't answer\./);
  load = later();
  await click(button("Try again"));
  await act(async () => load.resolve(view(DEFAULT)));
  assert.deepEqual(rows(div), [
    "design: DesignerDesign · off",
    "build: DevForge",
    "check: Check · all at onceQAProbeSecurityNo one: skippedUI tickets onlyDesignerNo one: skipped",
    "final_review: Code reviewerNo one: skipped",
  ]);
  assert.equal(div.querySelectorAll("[data-node]").length, 6, "one node per role");
  assert.ok(div.querySelector("[data-loop]"), "the red loop from the checks back to the Dev");
  assert.match(text(div), /A failed check goes back to the Dev, then every check runs again\./);
  assert.match(text(div), /ChangesMade from the Ticket reviewers setting$/, "never edited: the first line only");
  await unmount();

  // No check step: no loop, no legend.
  api.loftflow = async () => view(removeStep(DEFAULT, 2));
  const second = await render(h(LoftFlowCard, { project: "loft" }));
  assert.equal(second.div.querySelector("[data-loop]"), null);
  assert.doesNotMatch(text(second.div), /A failed check/);
  await second.unmount();
});

test("a node opens its panel; removing its role saves at once with Undo, and a failed save puts it back with one line", async () => {
  noProposal();
  api.loftflow = async () => view(DEFAULT);
  const sent: FlowStep[][] = [];
  let save = later<LoftFlowView>();
  api.setLoftflow = (_p: string, steps: FlowStep[]) => (sent.push(steps), save.promise);
  const { div, unmount } = await render(h(LoftFlowCard, { project: "loft" }));

  await click(node("QA"));
  assert.equal(panel()?.getAttribute("aria-label"), "QA: Check");
  assert.match(text(panel()!), /Check · step 3 of 4QAProbe.*Runs onEvery ticket.*In this step, all at onceQA.*Security.*Designer/);
  assert.equal(button("Remove the Build step"), undefined);
  await click(button("Remove Security"));
  assert.deepEqual(sent[0][2].roles.map((r) => r.role), ["qa", "designer"]);
  assert.doesNotMatch(rows(div)[2], /Security/, "shown at once");
  await act(async () => save.reject(new Error("the server didn't answer")));
  assert.match(rows(div)[2], /Security/, "put back");
  assert.match(text(div), /Couldn't save: the server didn't answer\. Your change was undone\./);

  save = later();
  await click(button("Remove Security"));
  await act(async () => save.resolve(view(sent[1])));
  assert.match(text(document.body), /Removed Security from Check/);
  assert.doesNotMatch(text(div), /Couldn't save/);
  save = later();
  await click(button("Undo"));
  assert.deepEqual(sent[2], DEFAULT, "Undo saves the flow back");
  await unmount();
});

test("the panel: the Design switch, Move up and down among the checks, + Role, and removing a step closes it", async () => {
  noProposal();
  const two = addCheckStep(DEFAULT, "security");
  let shown = view(two);
  api.loftflow = async () => shown;
  const sent: FlowStep[][] = [];
  api.setLoftflow = async (_p: string, steps: FlowStep[]) => (sent.push(steps), (shown = view(steps, [{ at: new Date().toISOString(), by: "user", before: { steps: two }, after: { steps } }])));
  const { div, unmount } = await render(h(LoftFlowCard, { project: "loft" }));

  await click(node("Designer"));
  assert.equal(panel()?.getAttribute("aria-label"), "Designer: Design");
  await click(panel()!.querySelector('[role="switch"]')!);
  assert.equal(sent[0][0].on, true);
  assert.match(text(div), /ChangesYou turned the Design step onjust now/);
  await click(button("Close"));
  assert.equal(panel(), null);

  // The lone Security step (step 4): up only.
  const lone = all("[data-node]").filter((b) => b.getAttribute("aria-label")?.startsWith("Security,"))[1];
  await click(lone);
  assert.match(text(panel()!), /step 4 of 5/);
  assert.equal(button("Move down").hasAttribute("disabled"), true, "the Code Review stays last");
  await click(button("Move up"));
  assert.deepEqual(kinds(sent[1]), ["design", "build", "security", "qa+security+designer", "final_review"]);
  assert.match(text(panel()!), /step 3 of 5/, "the panel follows its step");
  assert.equal(button("Move up").hasAttribute("disabled"), true, "never above the Build");

  await click(button("+ Role"));
  assert.deepEqual(all('[role="menuitem"]').map((b) => b.textContent), ["QAProbe", "DesignerNo one on the team: the step skips it", "Code reviewerNo one on the team: the step skips it"]);
  await click(all('[role="menuitem"]')[0]);
  assert.deepEqual(sent[2][2].roles, [{ role: "security" }, { role: "qa" }]);

  await click(button("Remove the Check step"));
  assert.deepEqual(kinds(sent[3]), ["design", "build", "qa+security+designer", "final_review"]);
  assert.equal(panel(), null, "its node is gone: the panel closes");
  await unmount();
});

test("an edge's words change which tickets a role runs on; Add a check step and Add Code Review stay under the graph", async () => {
  noProposal();
  let shown = view(removeStep(DEFAULT, 3));
  api.loftflow = async () => shown;
  api.projectLabels = async () => ({ repo: "o/loft", labels: ["backend", "ui"] });
  const sent: FlowStep[][] = [];
  api.setLoftflow = async (_p: string, steps: FlowStep[]) => (sent.push(steps), (shown = view(steps)));
  const { div, unmount } = await render(h(LoftFlowCard, { project: "loft" }));

  await click(button("Designer runs on: UI tickets only. Change"));
  await act(async () => {});
  assert.deepEqual(all('[role="menuitemradio"]').map((b) => [b.textContent, b.getAttribute("aria-checked")]), [["Every ticket", "false"], ["backend", "false"], ["ui", "true"]]);
  await click(all('[role="menuitemradio"]')[1]);
  assert.deepEqual(sent[0][2].roles[2], { role: "designer", label: "backend" });
  assert.match(rows(div)[2], /Backend tickets only/);
  assert.match(text(document.body), /Put Designer in Check only on backend tickets/, "with Undo");
  await click(button("Designer runs on: Backend tickets only. Change"));
  await click(all('[role="menuitemradio"]')[0]);
  assert.deepEqual(sent[1][2].roles[2], { role: "designer" }, "Every ticket clears it");
  assert.equal(button("Designer runs on: every ticket. Change"), undefined, "no words on an edge to every ticket");

  await click(button("Add Code Review"));
  assert.deepEqual(kinds(sent[2]), ["design", "build", "qa+security+designer", "final_review"]);
  await click(button("Add a check step"));
  await click(all('[role="menuitem"]')[0]);
  assert.deepEqual(kinds(sent[3]), ["design", "build", "qa+security+designer", "qa", "final_review"]);
  await unmount();
});

test("an edit made while a save runs shows at once and saves right after it, never dropped; a failed save takes it too", async () => {
  noProposal();
  api.loftflow = async () => view(DEFAULT);
  const sent: FlowStep[][] = [];
  const answers: ReturnType<typeof later<LoftFlowView>>[] = [];
  api.setLoftflow = (_p: string, steps: FlowStep[]) => {
    sent.push(steps);
    const a = later<LoftFlowView>();
    answers.push(a);
    return a.promise;
  };
  const { div, unmount } = await render(h(LoftFlowCard, { project: "loft" }));

  await click(node("QA"));
  await click(button("Remove Security"));
  await click(button("Remove Designer"));
  assert.equal(sent.length, 1, "one save at a time");
  assert.doesNotMatch(rows(div)[2], /Designer/, "the second edit shows at once");
  await act(async () => answers[0].resolve(view(sent[0])));
  assert.doesNotMatch(rows(div)[2], /Designer/, "the first answer doesn't put Designer back");
  assert.equal(sent.length, 2, "the waiting edit saves next");
  assert.deepEqual(sent[1][2].roles.map((r) => r.role), ["qa"]);
  await act(async () => answers[1].resolve(view(sent[1])));
  assert.match(text(document.body), /Removed Designer from Check.*Undo/);

  await click(button("Remove QA"));
  await click(node("Designer"));
  await click(panel()!.querySelector('[role="switch"]')!);
  await act(async () => answers[2].reject(new Error("the server didn't answer")));
  assert.equal(sent.length, 3, "the waiting edit isn't sent");
  assert.equal(panel()!.querySelector('[role="switch"]')!.getAttribute("aria-checked"), "false", "Design is back off");
  assert.match(rows(div)[2], /QA/);
  assert.match(text(div), /Couldn't save: the server didn't answer\./);
  await unmount();
});

test("a Lead's proposal waiting in Needs you shows on the graph with its marks; Now shows the flow to edit", async () => {
  const proposed = removeStep(setDesign(DEFAULT, true), 3);
  api.needsYouList = async () => ({
    items: [
      { id: "loftflow:7", type: "loftflow", title: "Design UI tickets first", agent: { id: "lead", name: "Loft Lead" }, loftflow: { id: 7, project: "loft", now: { steps: DEFAULT }, proposed: { steps: proposed }, stale: false, roles: ROLES, lead_avatar: null } },
      { id: "loftflow:8", type: "loftflow", title: "Another project", agent: null, loftflow: { id: 8, project: "acme", now: { steps: DEFAULT }, proposed: { steps: DEFAULT }, stale: false, roles: ROLES, lead_avatar: null } },
    ],
  });
  api.loftflow = async () => view(DEFAULT);
  const { div, unmount } = await render(h(LoftFlowCard, { project: "loft" }));
  await act(async () => {});
  const strip = div.querySelector("[data-loftflow-proposal]")!;
  assert.match(text(strip), /Loft Lead proposes a change: Design UI tickets first/);
  assert.equal(strip.querySelector("a")!.getAttribute("href"), "/needs-you?item=loftflow%3A7");
  assert.deepEqual(rows(div), [
    "design: DesignerNo one: skippedNew",
    "build: DevForge",
    "check: Check · all at onceQAProbeSecurityNo one: skippedUI tickets onlyDesignerNo one: skipped",
    "final_review: Code reviewerNo one: skippedRemoved",
  ]);
  assert.equal(div.querySelector("button[data-node]"), null, "read-only: approve or reject it in Needs you");
  assert.equal(button("Add a check step"), undefined);

  await click(button("Now"));
  assert.match(rows(div)[0], /Design · off/);
  assert.ok(node("QA"), "the flow now, to edit");
  assert.ok(button("Add a check step"));
  await unmount();
});
