// The LoftFlow editor in Project settings (#990): its list operations keep the fixed shape, each change reads as one
// log line, and the card (in jsdom, `api` stubbed) saves every edit at once, undoes a failed one and offers Undo.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h, type ReactNode } from "react";
import {
  addCheckStep, addFinalReview, addRole, changeLine, describeChange, missingRoles, moveStep, removeRole, removeStep, setDesign, setLabel,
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

// The card, rendered.
let vite: ViteDevServer;
let api: any;
let LoftFlowCard: (p: { project: string }) => ReactNode;
let Toaster: () => ReactNode;
let createRoot: typeof import("react-dom/client").createRoot;
before(async () => {
  ({ createRoot } = await import("react-dom/client"));
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
  ({ api } = await vite.ssrLoadModule("/src/lib/api.ts"));
  ({ LoftFlowCard } = await vite.ssrLoadModule("/src/components/LoftFlowCard.tsx"));
  ({ Toaster } = await vite.ssrLoadModule("/src/components/FloatingBar.tsx"));
});
after(() => vite.close());

function later<T>() {
  let resolve!: (v: T) => void, reject!: (e: Error) => void;
  const promise = new Promise<T>((res, rej) => ((resolve = res), (reject = rej)));
  return { promise, resolve, reject };
}
const view = (steps: FlowStep[], log: LoftFlowView["log"] = []): LoftFlowView => ({
  project: "loft",
  flow: { steps },
  default: log.length === 0,
  log,
  roles: [
    { role: "dev", label: "Dev", agent: { id: "d", name: "Forge", avatar: { svg: "<svg/>" } } },
    { role: "qa", label: "QA", agent: { id: "q", name: "Probe", avatar: { svg: "<svg/>" } } },
    { role: "security", label: "Security", agent: null },
    { role: "designer", label: "Designer", agent: null },
    { role: "code_reviewer", label: "Code reviewer", agent: null },
  ],
});

async function render(el: ReactNode) {
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  await act(async () => root.render(h("div", null, el, h(Toaster))));
  return { div, unmount: () => act(() => root.unmount()) };
}
const button = (div: Element, label: string) => [...div.querySelectorAll("button")].find((b) => (b.getAttribute("aria-label") ?? b.textContent!.trim()) === label)!;
const click = (el: Element) => act(async () => void el.dispatchEvent(new MouseEvent("click", { bubbles: true })));
const text = (div: Element) => div.textContent!.replace(/\s+/g, " ");

test("the card loads the flow on a rail, with skeletons first and Try again after a failed load", async () => {
  let load = later<LoftFlowView>();
  api.loftflow = () => load.promise;
  const { div, unmount } = await render(h(LoftFlowCard, { project: "loft" }));
  assert.equal(div.querySelectorAll(".skeleton").length, 3, "three step skeletons");
  await act(async () => load.reject(new Error("the server didn't answer")));
  assert.match(text(div), /Couldn't load the LoftFlow: the server didn't answer\./);
  load = later();
  await click(button(div, "Try again"));
  await act(async () => load.resolve(view(DEFAULT)));
  const steps = [...div.querySelectorAll("ol > li")].map((li) => li.textContent);
  assert.equal(steps.length, 4);
  assert.match(steps[0]!, /Designbefore the buildDesigneronly on ui/);
  assert.match(steps[2]!, /CheckQAProbeSecurityDesignerui\+ Role|CheckQASecurityDesignerui\+ Role/);
  assert.match(text(div), /ChangesMade from the Ticket reviewers setting$/, "never edited: the first line only");
  assert.equal(button(div, "Remove the Build step"), undefined, "the Build can't be removed");
  await unmount();
});

test("an edit saves at once; a failed save puts it back and says so under the step", async () => {
  api.loftflow = async () => view(DEFAULT);
  const sent: FlowStep[][] = [];
  let save = later<LoftFlowView>();
  api.setLoftflow = (_p: string, steps: FlowStep[]) => (sent.push(steps), save.promise);
  const { div, unmount } = await render(h(LoftFlowCard, { project: "loft" }));

  await click(button(div, "Remove QA"));
  assert.deepEqual(sent[0][2].roles.map((r) => r.role), ["security", "designer"]);
  assert.doesNotMatch(div.querySelectorAll("ol > li")[2].textContent!, /QA/, "shown at once");
  await act(async () => save.reject(new Error("the server didn't answer")));
  assert.match(div.querySelectorAll("ol > li")[2].textContent!, /QA.*Couldn't save: the server didn't answer\. Your change was undone\./);

  // The Design switch, saved; the log line comes back with the view.
  save = later();
  await click(div.querySelector('[role="switch"]')!);
  assert.equal(sent[1][0].on, true);
  await act(async () => save.resolve(view(setDesign(DEFAULT, true), [{ at: new Date().toISOString(), by: "user", before: { steps: DEFAULT }, after: { steps: setDesign(DEFAULT, true) } }])));
  assert.match(text(div), /ChangesYou turned the Design step onjust nowMade from the Ticket reviewers setting$/);
  assert.doesNotMatch(text(div), /Couldn't save/);
  await unmount();
});

test("removing the Code Review offers Undo, and Add Code Review brings it back", async () => {
  let shown = view(DEFAULT);
  api.loftflow = async () => shown;
  const sent: FlowStep[][] = [];
  api.setLoftflow = async (_p: string, steps: FlowStep[]) => (sent.push(steps), (shown = view(steps)));
  const { div, unmount } = await render(h(LoftFlowCard, { project: "loft" }));

  await click(button(div, "Remove the Code Review step"));
  assert.deepEqual(kinds(sent[0]), ["design", "build", "qa+security+designer"]);
  assert.match(text(div), /Removed the Code Review step/);
  assert.ok(button(div, "Add Code Review"), "Add Code Review shows below the rail");
  await click(button(div, "Undo"));
  assert.deepEqual(kinds(sent[1]), kinds(DEFAULT), "Undo saves the flow back");
  assert.equal(div.querySelectorAll("ol > li").length, 4);
  assert.equal(button(div, "Add Code Review"), undefined);
  await unmount();
});

test("+ Role lists the roles not in the step, dimming one with no one on the team; a label is picked from the repo's", async () => {
  api.loftflow = async () => view(removeRole(DEFAULT, 2, "security"));
  api.projectLabels = async () => ({ repo: "o/loft", labels: ["backend", "ui"] });
  const sent: FlowStep[][] = [];
  api.setLoftflow = async (_p: string, steps: FlowStep[]) => (sent.push(steps), view(steps));
  const { div, unmount } = await render(h(LoftFlowCard, { project: "loft" }));

  await click(button(div, "+ Role"));
  const items = [...div.querySelectorAll('[role="menuitem"]')].map((b) => b.textContent);
  assert.deepEqual(items, ["SecurityNo one on the team: the step skips it", "Code reviewerNo one on the team: the step skips it"]);
  await click(div.querySelector('[role="menuitem"]')!);
  assert.deepEqual(sent[0][2].roles.map((r) => r.role), ["qa", "designer", "security"], "added even with no one on the team");

  const qa = [...div.querySelectorAll('ol > li')][2].querySelector('[aria-haspopup="menu"]')!;
  await click(qa);
  await act(async () => {});
  assert.deepEqual([...div.querySelectorAll('[role="menuitemradio"]')].map((b) => b.textContent), ["Every ticket", "backend", "ui"]);
  await click([...div.querySelectorAll('[role="menuitemradio"]')][1]);
  assert.deepEqual(sent[1][2].roles[0], { role: "qa", label: "backend" });
  await unmount();
});

test("a menu opened near a phone's right edge moves left to stay on screen", async () => {
  const { menuShift } = await import("../src/lib/tipPosition.ts");
  assert.equal(menuShift(246, 288, 390), -160, "+ Role in Check at 390px: its right edge lands 16px inside the screen");
  assert.equal(menuShift(100, 288, 390), -14);
  assert.equal(menuShift(20, 288, 1280), 0, "fits: stays at its button");
  assert.equal(menuShift(100, 400, 390), -84, "wider than the screen: its left edge stays 16px inside");
});

test("an edit after a removal takes its Undo away, so Undo never drops that edit", async () => {
  api.loftflow = async () => view(DEFAULT);
  api.projectLabels = async () => ({ repo: "o/loft", labels: ["backend"] });
  const sent: FlowStep[][] = [];
  api.setLoftflow = async (_p: string, steps: FlowStep[]) => (sent.push(steps), view(steps));
  const { div, unmount } = await render(h(LoftFlowCard, { project: "loft" }));

  await click(button(div, "Remove Security"));
  assert.ok(button(div, "Undo"), "the removal offers Undo");
  await click([...div.querySelectorAll("ol > li")][2].querySelector('[aria-haspopup="menu"]')!);
  await act(async () => {});
  await click([...div.querySelectorAll('[role="menuitemradio"]')][1]);
  assert.deepEqual(sent[1][2].roles, [{ role: "qa", label: "backend" }, { role: "designer", label: "ui" }]);
  assert.equal(button(div, "Undo"), undefined, "the label edit took the Undo away");
  await unmount();
});

test("an edit made while a save runs shows at once and saves right after it, never dropped", async () => {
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
  const check = () => div.querySelectorAll("ol > li")[2].textContent!;

  // Design on, then × on QA while that save is still out.
  await click(div.querySelector('[role="switch"]')!);
  await click(button(div, "Remove QA"));
  assert.equal(sent.length, 1, "one save at a time");
  assert.doesNotMatch(check(), /QA/, "the second edit shows at once");
  await act(async () => answers[0].resolve(view(sent[0])));
  assert.doesNotMatch(check(), /QA/, "the first answer doesn't put QA back");
  assert.equal(sent.length, 2, "the waiting edit saves next");
  assert.equal(sent[1][0].on, true, "with the first edit in it");
  assert.deepEqual(sent[1][2].roles.map((r) => r.role), ["security", "designer"]);
  await act(async () => answers[1].resolve(view(sent[1])));
  assert.match(button(div, "Undo")?.textContent ?? "", /Undo/, "the removal's Undo shows once it saved");

  // A failed save takes the edit waiting on it with it, and says so.
  await click(button(div, "Remove Security"));
  await click(div.querySelector('[role="switch"]')!);
  await act(async () => answers[2].reject(new Error("the server didn't answer")));
  assert.equal(sent.length, 3, "the waiting edit isn't sent");
  assert.equal(div.querySelector('[role="switch"]')!.getAttribute("aria-checked"), "true", "Design is back on");
  assert.match(check(), /Security.*Couldn't save: the server didn't answer\. Your change was undone\./);
  await unmount();
});
