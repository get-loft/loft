// The LoftFlow editor in Project settings (#990, #1032): its list operations keep the fixed shape, each change reads as
// one log line, a proposal's marks come from the two flows, the graph's layout follows the canvas width, and the card
// (in jsdom, `api` stubbed) draws the agent graph, keeps every edit and template pick in a draft until Save (#1186),
// asks before leaving one, and shows a waiting proposal with its marks.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h, type ReactNode } from "react";
import {
  addCheckStep, addFinalReview, addRole, changeLine, describeChange, designerJobs, designWords, graphRows, missingRoles, moveStep, plainWords, proposalRows, removeRole,
  removeStep, setDesign, setLabel, stepName, TEMPLATES,
  type FlowRole, type FlowStep, type LoftFlowView,
} from "../src/lib/loftflow.ts";
import { layout } from "../src/lib/flowLayout.ts";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/projects/loft", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "MouseEvent", "KeyboardEvent", "requestAnimationFrame"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });
// jsdom has no layout: the canvas is `width` wide, and xl (the side panel) is `xl`.
let width = 390;
let xl = false;
// md: from a tablet up (the bar names the changes); off, a phone (it counts them).
let md = false;
Object.defineProperty(dom.window.HTMLElement.prototype, "clientWidth", { get: () => width });
const matchMedia = (q: string) => ({ matches: q.includes("80rem") ? xl : q.includes("48rem") ? md : false, media: q, addEventListener() {}, removeEventListener() {} });
Object.assign(dom.window, { matchMedia });
Object.assign(globalThis, { matchMedia, ResizeObserver: class { observe() {} unobserve() {} disconnect() {} } });
// The live event stream: `emit` sends the card an event.
let stream: { onmessage?: (m: { data: string }) => void } | null = null;
Object.assign(globalThis, { EventSource: class { constructor() { stream = this; } addEventListener() {} removeEventListener() {} close() {} } });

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
  const dropped = DEFAULT.filter((s) => s.kind !== "design");
  assert.deepEqual(setDesign(dropped, true), setDesign(DEFAULT, true), "turned on with none: back first");
  assert.equal(setDesign(dropped, false), dropped);
  assert.deepEqual(graphRows(dropped).map((r) => `${r.kind}${r.on ? "" : "(off)"}`), ["design(off)", "build", "check", "final_review"]);
  assert.deepEqual(plain(dropped), plain(DEFAULT), "in plain words too, like a Design step that's off");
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

// ---- In plain words (#1049) ----
const TEAM: FlowRole[] = [["dev", "Dev"], ["qa", "QA"], ["security", "Security"], ["designer", "Designer"], ["code_reviewer", "Code reviewer"]].map(
  ([role, label]) => ({ role, label, agent: { id: role, ids: [role], name: role, avatar: { svg: "<svg/>" } } }),
);
// Each step as the list reads it: "2 Check: …", "- Design (off): …", a label as [label], a skipped role's line after "!".
const plain = (steps: FlowStep[], roles = TEAM) =>
  plainWords(steps, roles).map((s) => `${s.on ? s.n : "-"} ${s.name}: ${s.text.map((t) => (typeof t === "string" ? t : `[${t.label}]`)).join("")}${s.skipped.map((x) => ` ! ${x}`).join("")}`);
const LOFT = setDesign(DEFAULT, true);
const DESIGN_ON = "1 Design: The Designer draws the mockups for UI tickets. You approve them before the Dev builds.";
const DESIGN_OFF = "- Design: No mockups: the Dev builds from the ticket.";
const BUILT = "The Dev builds the ticket and opens it for review.";
const READS = "The Code reviewer reads the whole change once every ticket is done.";

test("in plain words: the loft project's flow, Design off with the Designer in Check, both, and neither", () => {
  const designer = ", and the Designer reviews the built screens of UI tickets. A fail sends it back to the Dev.";
  // The loft project's flow: Design on, Check with QA, Security and the Designer on UI tickets, the Code Review.
  assert.deepEqual(plain(LOFT), [DESIGN_ON, `2 Build: ${BUILT}`, `3 Check: QA and Security review each ticket after it's built${designer}`, `4 Code Review: ${READS}`]);
  // Design off, the Designer in Check: the same Check sentence; the off step has no number.
  assert.deepEqual(plain(DEFAULT), [DESIGN_OFF, `1 Build: ${BUILT}`, `2 Check: QA and Security review each ticket after it's built${designer}`, `3 Code Review: ${READS}`]);
  // Design on, no Designer in Check: QA checks against the mockups.
  const noDesigner = removeRole(LOFT, 2, "designer");
  assert.equal(plain(noDesigner)[2], "3 Check: QA and Security review each ticket after it's built. QA checks the screens against the approved mockups. A fail sends it back to the Dev.");
  // Neither: nobody reviews the screens.
  assert.equal(plain(removeRole(DEFAULT, 2, "designer"))[2], "2 Check: QA and Security review each ticket after it's built. Nobody reviews the screens. A fail sends it back to the Dev.");
  // No Code Review: dimmed, unnumbered.
  assert.equal(plain(removeStep(LOFT, 3))[3], "- Code Review: Nobody reads the whole change before it's ready to merge.");
});

test("in plain words, unusual flows: two check steps, a role nobody has, no check step, another label as a chip", () => {
  const two = addCheckStep(setLabel(removeRole(DEFAULT, 2, "security"), 2, "designer", "ui"), "security");
  assert.deepEqual(plain(setLabel(two, 3, "security", "login")).slice(2, 4), [
    "2 Check: QA reviews each ticket after it's built, and the Designer reviews the built screens of UI tickets. A fail sends it back to the Dev.",
    "3 Check: Then Security reviews tickets labelled [login]. A fail sends it back to the Dev.",
  ]);
  const noSecurity = TEAM.map((r) => (r.role === "security" ? { ...r, agent: null } : r));
  assert.equal(
    plain(removeRole(DEFAULT, 2, "designer"), noSecurity)[2],
    "2 Check: QA reviews each ticket after it's built. Nobody reviews the screens. A fail sends it back to the Dev. ! Security is skipped: no agent on this team has that role.",
  );
  // The Design step on with nobody in the Designer role: no mockups get drawn, so Check says nobody reviews the screens.
  const noDesigner = TEAM.map((r) => (r.role === "designer" ? { ...r, agent: null } : r));
  assert.deepEqual(plain(setDesign(removeRole(DEFAULT, 2, "designer"), true), noDesigner).slice(0, 3), [
    "1 Design: No mockups: the Dev builds from the ticket. ! The Designer is skipped: no agent on this team has that role.",
    `2 Build: ${BUILT}`,
    "3 Check: QA and Security review each ticket after it's built. Nobody reviews the screens. A fail sends it back to the Dev.",
  ]);
  assert.match(plain(LOFT, noDesigner)[2], /^3 Check: QA and Security review each ticket after it's built\. Nobody reviews the screens\./, "the Designer in Check skipped too");
  // No Code reviewer agent: the Code Review reads nothing, so nobody does, and Build goes by that.
  const noReader = TEAM.map((r) => (r.role === "code_reviewer" ? { ...r, agent: null } : r));
  const SKIPPED = " ! The Code reviewer is skipped: no agent on this team has that role.";
  assert.equal(plain(LOFT, noReader)[3], `4 Code Review: Nobody reads the whole change before it's ready to merge.${SKIPPED}`);
  assert.deepEqual(plain(TEMPLATES[0].steps, noReader), [DESIGN_OFF, "1 Build: The Dev builds the ticket. Nothing checks it before it's ready to merge.", `2 Code Review: Nobody reads the whole change before it's ready to merge.${SKIPPED}`]);
  assert.deepEqual(plain(TEMPLATES[0].steps), [DESIGN_OFF, "1 Build: The Dev builds the ticket. Nothing checks it before the Code Review.", `2 Code Review: ${READS} A fail sends it back to the Dev.`]);
  assert.equal(plain(setLabel(DEFAULT, 2, "qa", "backend"))[2], "2 Check: Security reviews each ticket after it's built, QA reviews tickets labelled [backend], and the Designer reviews the built screens of UI tickets. A fail sends it back to the Dev.");
});

test("the Designer's jobs in a flow, and each template's design line", () => {
  assert.deepEqual(designerJobs(LOFT).map((j) => `${j.kind}: ${j.text} ${j.does}`), ["design: Before the build: draws the mockups for UI tickets.", "check: After the build: reviews the built screens of UI tickets."]);
  assert.deepEqual(designerJobs(DEFAULT).map((j) => j.kind), ["check"], "the Design step off: only after the build");
  assert.deepEqual(designerJobs(removeRole(LOFT, 2, "designer")).map((j) => j.kind), ["design"]);
  assert.deepEqual(TEMPLATES.map((t) => designWords(t.steps)), [
    "No mockups, and nobody reviews the screens.",
    "The Designer reviews the built screens.",
    "Mockups first, then the Designer reviews the built screens.",
  ]);
});

// ---- The final review with more than the Code reviewer (#1401) ----
const FINAL = setLabel(addRole(addRole(DEFAULT, 3, "qa"), 3, "designer"), 3, "designer", "ui");

test("the final review takes the check roles, each on every spec or those with a label, and its last one removes it", () => {
  const name = (r: string) => ({ qa: "QA", designer: "Designer" })[r] ?? r;
  assert.deepEqual(FINAL[3].roles, [{ role: "code_reviewer" }, { role: "qa" }, { role: "designer", label: "ui" }]);
  assert.deepEqual(missingRoles(FINAL[3]), ["security"]);
  assert.deepEqual([stepName(DEFAULT[3]), stepName(FINAL[3])], ["Code Review", "Final review"]);
  const qaOnly = removeRole(removeRole(FINAL, 3, "code_reviewer"), 3, "designer");
  assert.deepEqual(qaOnly[3].roles, [{ role: "qa" }]);
  assert.deepEqual(kinds(removeRole(qaOnly, 3, "qa")), ["design", "build", "qa+security+designer"]);
  const say = (before: FlowStep[], after: FlowStep[]) => describeChange(before, after, name);
  assert.equal(say(DEFAULT, addRole(DEFAULT, 3, "qa")), "added QA to the final review");
  assert.equal(say(FINAL, removeRole(FINAL, 3, "qa")), "removed QA from the final review");
  assert.equal(say(setLabel(FINAL, 3, "designer", null), FINAL), "put Designer in the final review only on specs with ui tickets");
  assert.equal(say(FINAL, setLabel(FINAL, 3, "designer", null)), "put Designer in the final review on every spec");
  assert.equal(say(qaOnly, removeStep(qaOnly, 3)), "removed the final review with QA");
  assert.equal(say(addRole(removeRole(DEFAULT, 2, "qa"), 3, "qa"), DEFAULT), "used the Careful template", "two parts of the flow");
});

test("the final review in plain words, the Designer's job in it and a proposal's marks", () => {
  assert.equal(plain(FINAL)[3], "3 Final review: Once every ticket is done, the Code reviewer reads the whole change, QA tries the whole spec and the Designer goes through its screens if it has UI tickets, all at once.");
  const quick = removeStep(FINAL, 2);
  assert.deepEqual(plain(quick).slice(1), [
    "1 Build: The Dev builds the ticket. Nothing checks it before the final review.",
    "2 Final review: Once every ticket is done, the Code reviewer reads the whole change, QA tries the whole spec and the Designer goes through its screens if it has UI tickets, all at once. A fail sends it back to the Dev.",
  ]);
  assert.doesNotMatch(plain(removeRole(FINAL, 2, "designer"))[2], /Nobody reviews the screens/, "the Designer does, at the end");
  assert.deepEqual(designerJobs(quick).map((j) => `${j.text} ${j.does}`), ["At the end: goes through the whole spec's screens, if it has UI tickets."]);
  assert.deepEqual(proposalRows(DEFAULT, removeRole(FINAL, 3, "code_reviewer"))[3].roles, [{ role: "qa", mark: "new" }, { role: "designer", label: "ui", mark: "new" }, { role: "code_reviewer", mark: "removed" }]);
});

test("the final review draws as a frame with more than one agent, joined to the loop, + Add a check step still above it", () => {
  for (const W of [880, 358, 288]) {
    const l = layout(graphRows(FINAL), W, true);
    const [check, final] = [l.rows[2], l.rows[3]];
    assert.ok(final.frame && final.nodes.every((n) => n.x - n.w / 2 >= final.frame![0] && n.x + n.w / 2 <= final.frame![2] && n.y + n.h / 2 <= final.frame![3]), `inside its frame at ${W}`);
    assert.equal(l.loop.length, 2);
    assert.ok(l.add!.y > check.frame![3] && l.add!.y < final.frame![1], `between the two at ${W}`);
    const tag = final.nodes[2].tag!;
    assert.equal(tag.w, Math.ceil("UI specs only".length * 6.3 + 16));
    assert.ok(tag.y - 9 > check.frame![3] && tag.x + tag.w / 2 <= W, `its label clear of the check frame at ${W}`);
  }
});

test("a template that changes more than one part of the flow reads as using it; one change still reads as itself", () => {
  const mine = setDesign(addCheckStep(DEFAULT, "security"), true);
  assert.equal(changeLine({ at: "", by: "user", before: { steps: mine }, after: { steps: TEMPLATES[0].steps } }), "You used the Quick template");
  assert.equal(describeChange(TEMPLATES[1].steps, TEMPLATES[2].steps), "turned the Design step on", "Careful to Full team is one switch");
  const split = addCheckStep(removeRole(removeRole(LOFT, 2, "designer"), 2, "security"), "security");
  assert.deepEqual(kinds(split), ["design", "build", "qa", "security", "final_review"]);
  assert.equal(describeChange(split, TEMPLATES[2].steps), "used the Full team template", "only the checks differ, by more than one edit");
  const labelled = setLabel(setLabel(addCheckStep(removeRole(DEFAULT, 2, "security"), "security"), 2, "designer", "ui"), 3, "security", "login");
  assert.equal(describeChange(labelled, TEMPLATES[1].steps), "used the Careful template");
  assert.equal(describeChange(split, removeStep(split, 3)), "removed the check step with security", "one edit still reads as itself");
});

test("a proposal's rows: a role New, Removed or Changed, a moved step Changed on its frame, a dropped step Removed in its old place", () => {
  const marks = (now: FlowStep[], proposed: FlowStep[]) =>
    proposalRows(now, proposed).map((r) => `${r.kind}${r.on ? "" : "(off)"}${r.mark ? `[${r.mark}]` : ""}: ${r.roles.map((x) => `${x.role}${x.mark ? `:${x.mark}` : ""}`).join(" ")}`);
  // Design on, QA labelled, Security out of the first step into a new one after it, no Code Review.
  const proposed = addCheckStep(removeStep(removeRole(setLabel(setDesign(DEFAULT, true), 2, "qa", "backend"), 2, "security"), 3), "security");
  assert.deepEqual(marks(DEFAULT, proposed), [
    "design: designer:changed",
    "build: dev",
    "check: qa:changed designer security:removed",
    "check[new]: security",
    "final_review: code_reviewer:removed",
  ]);
  // Two check steps swapped: same roles, so each frame moved, nothing else.
  const two = addCheckStep(DEFAULT, "security");
  assert.deepEqual(marks(two, moveStep(two, 3, 2)).slice(2, 4), ["check[changed]: security", "check[changed]: qa security designer"]);
  // A check step dropped: drawn Removed where it was; no Code Review now or proposed: its ghost.
  assert.deepEqual(marks(removeStep(two, 4), removeStep(DEFAULT, 3)).slice(2), ["check: qa security designer", "check[removed]: security", "final_review(off): code_reviewer"]);
  assert.deepEqual(marks(removeStep(DEFAULT, 3), DEFAULT).at(-1), "final_review: code_reviewer:new");
  // The Design step dropped: Removed in its place; added: New.
  const noDesign = DEFAULT.filter((s) => s.kind !== "design");
  assert.deepEqual(marks(DEFAULT, noDesign).slice(0, 2), ["design(off): designer:removed", "build: dev"]);
  assert.deepEqual(marks(noDesign, DEFAULT)[0], "design(off): designer:new");
});

test("the layout: the 1280 frame's numbers when wide, scaled when compact; frames meet halfway, two pills that touch move along, a ghost Code Review", () => {
  const wide = layout(graphRows(DEFAULT), 880);
  const box = (b: { x: number; y: number; w: number; h: number }) => [b.x, b.w, b.h];
  assert.deepEqual(box(wide.start), [330, 124, 28]);
  assert.deepEqual(wide.rows.map((r) => r.nodes.map(box)), [[[330, 214, 48]], [[330, 214, 50]], [[125, 180, 50], [330, 180, 50], [535, 180, 50]], [[330, 214, 50]]]);
  const frame = wide.rows[2].frame!;
  assert.deepEqual([frame[0], frame[2], frame[3] - frame[1]], [22, 638, 83], "the frame: 616 wide from x 22, its nodes 20 under its top border");
  assert.match(wide.loop[0], /^M638 \d+H662A14 14 0 0 0 676 \d+V\d+A14 14 0 0 0 662 \d+H440$/, "from the frame up the loop column into the Dev");
  assert.match(wide.loop[1], /^M437 /, "the Code reviewer joins it");
  assert.deepEqual(wide.note && wide.note.x, 690, "the caption beside the loop from 850");
  assert.equal(layout(graphRows(DEFAULT), 700).note, null, "else the legend under the canvas says it");
  assert.equal(wide.rows[0].nodes[0].tag, null, "the Design step off: no label pill");
  assert.ok(layout(graphRows(setDesign(DEFAULT, true)), 880).rows[0].nodes[0].tag, "on: its label in words");
  const dc = wide.rows[2].nodes[2].tag!;
  assert.deepEqual([Math.round(dc.x), Math.round(dc.y)], [433, Math.round((wide.rows[1].nodes[0].y + 25 + wide.rows[2].nodes[2].y - 25) / 2)], "the middle of its edge");
  assert.equal(wide.add, null, "read-only: no + Add a check step");
  assert.ok(layout(graphRows(DEFAULT), 880, true).add, "editable: + Add a check step");

  // At 390 the canvas is 358: the frame from 24 to 318, its nodes stacked and, under 90 wide, without their line.
  const phone = layout(graphRows(DEFAULT), 358);
  assert.deepEqual([phone.rows[2].frame![0], phone.rows[2].frame![2]], [24, 318]);
  assert.ok(phone.rows[2].nodes.every((n) => n.stacked && n.bare && n.w < 90));
  assert.deepEqual(box(phone.rows[1].nodes[0]), [171, 236, 46]);
  assert.equal(layout(graphRows(DEFAULT), 288).rows[2].frame![0], 12, "under 340 the frame starts at 12");
  assert.ok(layout(graphRows(DEFAULT), 288).rows.every((r) => r.nodes.every((n) => n.x - n.w / 2 >= 0 && n.x + n.w / 2 <= 288)), "nothing leaves a 320 phone's canvas");

  // Two check steps: their edges meet halfway between the frames. Two labelled roles side by side would touch at the
  // middle, so the gap grows by a band and each pill sits in it, above the frame, over its node, clear of the caption.
  const labelled = setLabel(setLabel(addCheckStep(DEFAULT, "security"), 2, "qa", "backend"), 2, "security", "ui");
  const two = layout(graphRows(labelled), 880);
  assert.equal(two.edges.filter((e) => !e.arrow).length, 3, "three edges into the meeting point, no arrowhead");
  const [qa, sec] = two.rows[2].nodes;
  const top = two.rows[2].frame![1];
  assert.equal(top - (two.rows[1].nodes[0].y + 25), 53 + 24, "the band");
  assert.deepEqual([qa.tag!.x, qa.tag!.y, sec.tag!.x, sec.tag!.y], [qa.x, top - 19, sec.x, top - 19]);
  assert.ok(Math.abs(qa.tag!.x - sec.tag!.x) >= (qa.tag!.w + sec.tag!.w) / 2, "so they don't touch");
  assert.ok(qa.tag!.y + 9 < top - 8, "above the caption on the frame's border");
  assert.equal(two.loop.length, 3, "both frames and the Code reviewer join the loop");
  const one = layout(graphRows(setLabel(DEFAULT, 2, "qa", "backend")), 358).rows[2];
  assert.equal(one.nodes[0].tag!.y, one.frame![1] - 19, "on a phone a lone pill would cover the caption: the band too");
  const design = layout(graphRows(setLabel(setDesign(DEFAULT, true), 0, "designer", "ui")), 358).rows[0].nodes[0];
  assert.equal(design.y - design.h / 2 - (12 + 26), 20 + 24, "the Design step's pill gets its band");

  // A label pill always says its words in full, inside the canvas; in a band, pills never overlap.
  const inBand = (rows: ReturnType<typeof layout>["rows"], W: number) => {
    const tags = rows.flatMap((r) => r.nodes.flatMap((n) => (n.tag ? [n.tag] : [])));
    for (const t of tags) assert.ok(t.x - t.w / 2 >= 0 && t.x + t.w / 2 <= W - 20 - 6, "inside the canvas, clear of the loop");
    tags.forEach((a, i) => tags.slice(i + 1).forEach((b) => assert.ok(Math.abs(a.y - b.y) >= 18 || Math.abs(a.x - b.x) >= (a.w + b.w) / 2, "no two overlap")));
    return tags;
  };
  const three = setLabel(setLabel(setLabel(DEFAULT, 2, "qa", "backend"), 2, "security", "backend"), 2, "designer", "backend");
  for (const [W, rows] of [[358, 2], [288, 3]]) {
    const tags = inBand(layout(graphRows(three), W).rows, W);
    assert.ok(tags.length === 3 && tags.every((t) => t.w === Math.ceil("backend tickets only".length * 6.3 + 16)), `full words at ${W}`);
    assert.equal(new Set(tags.map((t) => t.y)).size, rows, `in ${rows} rows at ${W}`);
  }
  assert.equal(layout(graphRows(three), 880).rows[2].nodes[0].tag!.w, 142, "wide too");

  // Four agents on a phone: two lines of two in the frame, none under 64 wide, one edge in and one out, the labels
  // as their nodes' lines.
  const four = addRole(three, 2, "code_reviewer");
  for (const W of [358, 288]) {
    const r = layout(graphRows(four), W).rows[2];
    assert.ok(r.wrapped);
    assert.deepEqual(r.nodes.map((n) => Math.round(n.y) > Math.round(r.nodes[0].y)), [false, false, true, true]);
    assert.ok(r.nodes.every((n) => n.w >= 64 && !n.tag && n.x - n.w / 2 >= r.frame![0] && n.x + n.w / 2 <= r.frame![2]));
    assert.ok(r.nodes.every((n) => n.y + n.h / 2 <= r.frame![3]), "inside the frame");
  }
  const wrapped = layout(graphRows(four), 358);
  assert.equal(wrapped.edges.filter((e) => new RegExp(`[ V]${wrapped.rows[2].frame![1] - 10}$`).test(e.d)).length, 1, "one edge into the frame, its arrowhead 10 above the border, clear of the caption");
  assert.equal(layout(graphRows(four), 880).rows[2].wrapped, false, "side by side when wide");
  assert.equal(layout(graphRows(DEFAULT), 288).rows[2].wrapped, false, "three still fit at 320");

  // Every frame keeps its nodes 20 under its top border, so the caption clears the arrowheads into them.
  assert.ok([880, 358].every((W) => layout(graphRows(DEFAULT), W).rows[2].nodes.every((n) => n.y - n.h / 2 === layout(graphRows(DEFAULT), W).rows[2].frame![1] + 20)));
  // A pill that would cross a frame's top border goes to the band above it.
  const second = setLabel(addCheckStep(DEFAULT, "security"), 3, "security", "security:findings");
  const sec2 = layout(graphRows(second), 880).rows[3];
  assert.equal(sec2.nodes[0].tag!.y, sec2.frame![1] - 19);
  // Up to 200 wide: one or two roles get room for "Reads the whole change"; three still get 180.
  assert.deepEqual(layout(graphRows(addRole(addCheckStep(DEFAULT, "code_reviewer"), 3, "security")), 880).rows[3].nodes.map((n) => n.w), [200, 200]);

  // A proposal's marks: its nodes sit low enough that a mark pill clears the frame's caption.
  const marked = layout(proposalRows(DEFAULT, four), 358).rows[2];
  assert.ok(marked.nodes[0].y - marked.nodes[0].h / 2 - 9 >= marked.frame![1] + 8);

  // No Code Review: its ghost, which doesn't join the loop.
  const none = layout(graphRows(removeStep(DEFAULT, 3)), 880);
  assert.deepEqual([none.rows[3].kind, none.rows[3].on], ["final_review", false]);
  assert.equal(none.loop.length, 1);
});

// The card, rendered.
let vite: ViteDevServer;
let api: any;
let LoftFlowCard: (p: { project: string }) => ReactNode;
let Toaster: () => ReactNode;
let MemoryRouter: any;
let router: any;
let createRoot: typeof import("react-dom/client").createRoot;
before(async () => {
  ({ createRoot } = await import("react-dom/client"));
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
  ({ api } = await vite.ssrLoadModule("/src/lib/api.ts"));
  ({ LoftFlowCard } = await vite.ssrLoadModule("/src/components/LoftFlowCard.tsx"));
  ({ Toaster } = await vite.ssrLoadModule("/src/components/FloatingBar.tsx"));
  router = await vite.ssrLoadModule("/test/withRouter.ts");
  ({ MemoryRouter } = router);
});
after(() => vite.close());

function later<T>() {
  let resolve!: (v: T) => void, reject!: (e: Error) => void;
  const promise = new Promise<T>((res, rej) => ((resolve = res), (reject = rej)));
  return { promise, resolve, reject };
}
const ROLES: LoftFlowView["roles"] = [
  { role: "dev", label: "Dev", agent: { id: "d", ids: ["d"], name: "Forge", avatar: { svg: "<svg/>" } } },
  { role: "qa", label: "QA", agent: { id: "q", ids: ["q"], name: "Probe", avatar: { svg: "<svg/>" } } },
  { role: "security", label: "Security", agent: null },
  { role: "designer", label: "Designer", agent: { id: "s", ids: ["s"], name: "Sketch", avatar: { svg: "<svg/>" } } },
  { role: "code_reviewer", label: "Code reviewer", agent: { id: "r", ids: ["r"], name: "Reader", avatar: { svg: "<svg/>" } } },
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
const node = (pick: string) => document.body.querySelector(`[data-pick="${pick}"]`)!;
const click = (el: Element) => act(async () => void el.dispatchEvent(new MouseEvent("click", { bubbles: true })));
const text = (el: Element) => el.textContent!.replace(/\s+/g, " ").trim();
const sheet = () => document.body.querySelector('[role="dialog"]');
const panel = () => document.body.querySelector("section[aria-label]:not([data-wide])");
// Each step of the flow, as its list item reads.
const steps = (div: Element) => [...div.querySelectorAll('ol[aria-label="LoftFlow"] > li')].map((li) => `${li.getAttribute("data-kind")}: ${text(li)}`);
const noProposal = () => (api.needsYouList = async () => ({ items: [] }));
const labels = () => (api.projectLabels = async () => ({ repo: "o/loft", labels: ["backend", "ui"] }));
/** The draft's bar at the bottom, and its words. */
const bar = () => all(".fixed").find((b) => b.querySelector("button") && /Discard/.test(text(b))) ?? null;
const barWords = () => text(bar()!.querySelector("p, span")!);
const saveDraft = async () => {
  await click(button("Save"));
  await act(async () => {});
};
const radio = (name: string) => all('input[type="radio"]').find((r) => text(r.parentElement!) === name) as HTMLInputElement;

test("the card draws the flow as the agent graph: a skeleton canvas first, Try again after a failed load, then a node per role, the frame, the edge's words and the loop", async () => {
  noProposal();
  width = 358;
  let load = later<LoftFlowView>();
  api.loftflow = () => load.promise;
  const { div, unmount } = await render(h(LoftFlowCard, { project: "loft" }));
  const busy = div.querySelector('[aria-busy="true"]')!;
  assert.equal(busy.getAttribute("aria-label"), "Loading the LoftFlow");
  assert.equal(busy.querySelectorAll(".skeleton").length, 8, "pill, node, node, three in the frame, node, pill");
  assert.equal(busy.querySelectorAll("path").length, 0, "no edges while loading");
  await act(async () => load.reject(new Error("the server didn't answer")));
  assert.match(text(div), /Couldn't load the LoftFlow: the server didn't answer\./);
  load = later();
  await click(button("Try again"));
  await act(async () => load.resolve(view(DEFAULT)));
  assert.deepEqual(steps(div), [
    "design: DesignerOff · no mockups",
    "build: DevBuilds it",
    "check: Check · all at onceQASecuritySkippedUI tickets onlyDesigner+ Add a check",
    "final_review: Code reviewerReads the whole change",
  ]);
  assert.match(text(div), /^LoftFlow.*Ticket ready.*Ready to merge.*\+ Add a check step/);
  assert.equal(node("check:0:security").getAttribute("aria-label"), "Security, no one on the team, skipped");
  assert.ok(!div.innerHTML.includes("outline-info"), "focus rings in the accent");
  assert.ok(all("[data-pick]").filter((b) => b.className.includes("flex-col")).every((b) => b.className.includes("text-center") && !b.className.includes("text-left")), "stacked nodes centred");
  assert.ok(button("+ Add a check").closest("span[class*='has-']")?.className.includes("z-30"), "its menu over the nodes after it");
  assert.equal(node("design:0:designer").getAttribute("aria-label"), "Designer, off");
  assert.ok(button("Designer checks UI tickets only. Change."), "the edge's words are a button");
  assert.equal(button("Check step 1 of 1. Change.").textContent, "Check · all at once");
  assert.equal(div.querySelectorAll("[data-loop]").length, 2, "the frame and the Code reviewer on the loop");
  assert.equal(div.querySelector("svg")!.getAttribute("aria-hidden"), "true");
  assert.match(text(div), /Didn't pass\? Back to the Dev\. Then every check runs again\.In plain words/, "the legend, under the canvas below 850, then the plain words");
  assert.match(text(div), /ChangesMade from the Ticket reviewers setting$/);
  await unmount();
});

test("a role's panel (the sheet below xl): Checks picks a label in one tap, in the draft; Discard brings the saved flow back", async () => {
  noProposal();
  labels();
  width = 358;
  let shown = view(DEFAULT);
  api.loftflow = async () => shown;
  const sent: FlowStep[][] = [];
  api.setLoftflow = async (_p: string, steps: FlowStep[]) => (sent.push(steps), (shown = view(steps)));
  const { div, unmount } = await render(h(LoftFlowCard, { project: "loft" }));
  assert.equal(bar(), null, "no draft, no bar");

  await click(node("check:0:qa"));
  assert.equal(sheet()?.getAttribute("aria-label"), "QA");
  assert.equal(node("check:0:qa").getAttribute("aria-expanded"), "true");
  assert.match(text(sheet()!), /QACheck step, with Security and DesignerDoesTries the change like a user would\.ChecksEvery ticketOnly tickets labelledbackenduiIf it doesn't passBack to the Dev\. Then every check runs again\.Remove from Check/);
  assert.equal(radio("Every ticket").checked, true);
  await act(async () => void radio("backend").click());
  assert.deepEqual(sent, [], "nothing saves");
  assert.ok(button("QA checks backend tickets only. Change."), "its words on its edge");
  assert.equal(barWords(), "1 change", "a phone: the count only");
  assert.doesNotMatch(text(document.body), /Undo/, "no toast, no per-edit Undo");
  assert.equal(div.querySelector("[data-draft-said]")!.textContent, "Unsaved changes.", "announced once, politely");

  await click(button("Remove from Check"));
  assert.equal(sheet(), null, "its node is gone: the panel closes");
  assert.equal(document.activeElement, node("check:0:"), "focus on its step's caption");
  assert.equal(barWords(), "2 changes");
  await click(button("Discard"));
  assert.equal(bar(), null);
  assert.deepEqual(sent, []);
  assert.match(steps(div)[2], /^check: Check · all at onceQA/, "the saved flow is back");
  assert.equal(div.querySelector("[data-draft-said]")!.textContent, "");
  await unmount();
});

test("the bar names the changes from md up, counts them over three; Save writes them as one change, and a failed save keeps the draft", async () => {
  noProposal();
  labels();
  width = 358;
  md = true;
  let shown = view(DEFAULT);
  api.loftflow = async () => shown;
  let answer = later<LoftFlowView>();
  const sent: FlowStep[][] = [];
  api.setLoftflow = (_p: string, steps: FlowStep[]) => (sent.push(steps), answer.promise);
  const { div, unmount } = await render(h(LoftFlowCard, { project: "loft" }));
  try {
    await click(node("check:0:qa"));
    await act(async () => void radio("backend").click());
    await click(button("Close"));
    assert.equal(barWords(), "Unsaved changes · Put QA in Check only on backend tickets");
    await click(node("check:0:security"));
    await click(button("Remove from Check"));
    assert.equal(barWords(), "Unsaved changes · Put QA in Check only on backend tickets, removed Security from Check");
    // Save and Discard come after the editor.
    const tab = all("button, input, textarea");
    assert.ok(tab.indexOf(button("Discard")) > tab.indexOf(button("+ Add a check step")));
    assert.ok(tab.indexOf(button("Save")) === tab.indexOf(button("Discard")) + 1);

    await click(button("Save"));
    assert.equal(button("Saving…").getAttribute("aria-busy"), "true");
    assert.ok((button("Saving…") as HTMLButtonElement).disabled && (button("Discard") as HTMLButtonElement).disabled, "both off while it saves");
    await act(async () => answer.reject(new Error("the server didn't answer")));
    assert.equal(barWords(), "Couldn't save: the server didn't answer");
    const why = bar()!.querySelector('[role="alert"]')!;
    assert.ok(why.className.includes("text-bad") && why.className.includes("basis-full") && why.className.includes("[overflow-wrap:anywhere]"), "the whole reason, on its own line");
    assert.doesNotMatch(why.className, /truncate/);
    assert.match(bar()!.querySelector(".pointer-events-auto")!.className, /rounded-2xl/, "a box, not a pill, while it's two lines");
    assert.ok(button("Discard") && button("Save"), "Discard and Save stay");
    assert.match(steps(div)[2], /backend tickets only/, "the draft stays");
    assert.doesNotMatch(steps(div)[2], /Security/);

    await click(node("design:0:designer"));
    await click(sheet()!.querySelector('[role="switch"]')!);
    await click(button("Close"));
    await click(node("final_review:0:code_reviewer"));
    await click(sheet()!.querySelector('[role="switch"]')!);
    await click(button("Close"));
    assert.equal(barWords(), "Unsaved changes · 4 changes");
    answer = later();
    await click(button("Save"));
    const draft = sent[1];
    await act(async () => answer.resolve(view(draft, [{ at: new Date().toISOString(), by: "user", before: { steps: DEFAULT }, after: { steps: draft } }])));
    assert.equal(sent.length, 2, "one save");
    assert.deepEqual(draft[2].roles, [{ role: "qa", label: "backend" }, { role: "designer", label: "ui" }]);
    assert.equal(draft[0].on, true);
    assert.deepEqual(kinds(draft), ["design", "build", "qa+designer"]);
    assert.equal(bar(), null, "saved: the bar goes");
    assert.equal(text(div).match(/ChangesYou [^]*?just now/)!.length, 1, "one line in Changes");
  } finally {
    md = false;
    await unmount();
  }
});

test("an edge's words open their role's panel on Checks", async () => {
  noProposal();
  labels();
  width = 358;
  api.loftflow = async () => view(DEFAULT);
  const { unmount } = await render(h(LoftFlowCard, { project: "loft" }));
  await click(button("Designer checks UI tickets only. Change."));
  await act(async () => {});
  assert.equal(sheet()?.getAttribute("aria-label"), "Designer");
  assert.equal(document.activeElement, radio("ui"), "focus on its label in Checks");
  await unmount();
});

test("a frame's panel: its agents and + Add a check, Move earlier and later among two check steps, Remove this step", async () => {
  noProposal();
  width = 358;
  const two = addCheckStep(DEFAULT, "security");
  let shown = view(two);
  api.loftflow = async () => shown;
  const sent: FlowStep[][] = [];
  api.setLoftflow = async (_p: string, steps: FlowStep[]) => (sent.push(steps), (shown = view(steps)));
  const { div, unmount } = await render(h(LoftFlowCard, { project: "loft" }));
  const draft = () => steps(div).map((s) => s.split(":")[0] === "check" ? s.replace(/^check: Check( · all at once)?/, "").replace(/\+ Add a check.*/, "") : s.split(":")[0]);

  await click(button("Check step 2 of 2. Change."));
  assert.match(text(sheet()!), /^CheckCheck step 2 of 2AgentsSecurity\+ Add a check/);
  assert.equal(button("Move later").hasAttribute("disabled"), true);
  await click(button("Move earlier"));
  assert.deepEqual(draft(), ["design", "build", "SecurityNo agent · skipped", "QASecuritySkippedUI tickets onlyDesigner", "final_review"]);
  assert.match(text(sheet()!), /Check step 1 of 2/, "the panel follows its step");
  assert.match(text(div), /Check moved to step 1 of 2\./);
  assert.equal(button("Move earlier").hasAttribute("disabled"), true);

  await click(sheet()!.querySelector('[aria-haspopup="menu"]')!);
  assert.deepEqual(all('[role="menuitem"]').map((b) => b.textContent), ["QAProbe", "DesignerSketch", "Code reviewerReader"]);
  await click(all('[role="menuitem"]')[0]);
  assert.match(draft()[2], /^Security.*QA/);

  await click(button("Remove this step"));
  assert.equal(sheet(), null);
  assert.equal(document.activeElement?.textContent, "+ Add a check step", "the step is gone: focus on + Add a check step");

  // + Add a check step, on the spine.
  await click(button("+ Add a check step"));
  await click(all('[role="menuitem"]')[0]);
  assert.equal(barWords(), "4 changes");
  assert.deepEqual(sent, [], "all in the draft");
  await saveDraft();
  assert.deepEqual(kinds(sent[0]), ["design", "build", "qa+security+designer", "qa", "final_review"]);
  await unmount();
});

test("the Design and Code Review switches: a ghost node opens its panel, the switch changes the draft, and no Code Review is a ghost", async () => {
  noProposal();
  width = 358;
  let shown = view(DEFAULT);
  api.loftflow = async () => shown;
  const sent: FlowStep[][] = [];
  api.setLoftflow = async (_p: string, steps: FlowStep[]) => (sent.push(steps), (shown = view(steps, [{ at: new Date().toISOString(), by: "user", before: { steps: DEFAULT }, after: { steps } }])));
  const { div, unmount } = await render(h(LoftFlowCard, { project: "loft" }));

  await click(node("design:0:designer"));
  // The Designer's panel says where it works in this flow: with the Design step off, only after the build.
  assert.match(text(sheet()!), /DesignerDesign stepIn this flowAfter the build: reviews the built screens of UI tickets\.Design stepDraw the mockups for UI tickets before the Dev builds them\./);
  await click(sheet()!.querySelector('[role="switch"]')!);
  assert.match(steps(div)[0], /^design: UI tickets onlyDesignerDraws the mockups/);
  assert.doesNotMatch(text(div), /You turned/, "Changes waits for Save");
  await click(button("Close"));
  await saveDraft();
  assert.equal(sent[0][0].on, true);
  assert.match(text(div), /ChangesYou turned the Design step onjust now/);

  await click(node("final_review:0:code_reviewer"));
  await click(sheet()!.querySelector('[role="switch"]')!);
  assert.equal(steps(div)[3], "final_review: Code reviewerOff · final read");
  assert.equal(sheet()!.querySelector('[role="switch"]')!.getAttribute("aria-checked"), "false", "the panel stays on its ghost");
  assert.ok(bar());
  await click(sheet()!.querySelector('[role="switch"]')!);
  assert.equal(bar(), null, "back at the saved flow: no draft");

  await click(button("Close"));
  await click(node("build:0:dev"));
  assert.match(text(sheet()!), /DevBuild stepDoesWrites the code and opens the pull request\.When a check failsThe ticket comes back here\..*Always in the flow\.$/);
  assert.equal(sent.length, 1);
  await unmount();
});

test("the final review takes QA and the Designer from its panel, on every spec or only those with a label, and lets the Code reviewer go", async () => {
  noProposal();
  labels();
  width = 880;
  api.loftflow = async () => view(DEFAULT);
  const sent: FlowStep[][] = [];
  api.setLoftflow = async (_p: string, steps: FlowStep[]) => (sent.push(steps), view(steps));
  const { div, unmount } = await render(h(LoftFlowCard, { project: "loft" }));
  const add = async (role: string) => {
    await click([...sheet()!.querySelectorAll("button")].find((b) => text(b) === "+ Add a check")!);
    await click([...sheet()!.querySelectorAll('[role="menuitem"]')].find((b) => text(b).startsWith(role))!);
  };

  await click(node("final_review:0:code_reviewer"));
  assert.match(text(sheet()!), /ChecksEvery specOnly specs with a ticket labelled/);
  assert.doesNotMatch(text(sheet()!), /Remove from/, "alone: the switch takes the step out");
  await add("QA");
  await add("Designer");
  assert.match(steps(div)[3], /^final_review: Final review · all at once.*Tries the whole spec/);
  await click(button("Close"));
  await click(node("final_review:0:designer"));
  await click(radio("ui"));
  assert.match(steps(div)[3], /UI specs only/);
  await click(button("Close"));
  await click(node("final_review:0:code_reviewer"));
  await click(button("Remove from the final review"));
  assert.equal(sheet(), null, "its panel goes with it");
  await saveDraft();
  assert.deepEqual(sent[0][3], { kind: "final_review", roles: [{ role: "qa" }, { role: "designer", label: "ui" }], on: true });
  await unmount();
});

test("a flow with no Design step (a proposal dropped it) shows its ghost; the switch puts it back before the Build", async () => {
  noProposal();
  width = 358;
  const dropped = DEFAULT.filter((s) => s.kind !== "design");
  let shown = view(dropped);
  api.loftflow = async () => shown;
  const sent: FlowStep[][] = [];
  api.setLoftflow = async (_p: string, steps: FlowStep[]) => (sent.push(steps), (shown = view(steps, [{ at: new Date().toISOString(), by: "user", before: { steps: dropped }, after: { steps } }])));
  const { div, unmount } = await render(h(LoftFlowCard, { project: "loft" }));

  assert.equal(steps(div)[0], "design: DesignerOff · no mockups", "a ghost, like a Design step that's off");
  await click(node("design:0:designer"));
  assert.equal(sheet()!.querySelector('[role="switch"]')!.getAttribute("aria-checked"), "false");
  await click(sheet()!.querySelector('[role="switch"]')!);
  await click(button("Close"));
  await saveDraft();
  assert.deepEqual(sent, [setDesign(DEFAULT, true)], "first, before the Build");
  assert.match(steps(div)[0], /^design: UI tickets onlyDesignerDraws the mockups/);
  assert.match(text(div), /ChangesYou turned the Design step onjust now/);
  await unmount();
});

test("at xl the panel sits beside the canvas: a hint with nothing picked, a region named by the role, Esc closes it", async () => {
  noProposal();
  labels();
  width = 880;
  xl = true;
  api.loftflow = async () => view(DEFAULT);
  const { div, unmount } = await render(h(LoftFlowCard, { project: "loft" }));
  try {
    assert.match(text(div), /In plain words.*Code Review.*Tap anything on the flow to change it\./, "the plain words fill the panel, the hint under them");
    assert.match(text(div), /Didn't pass\? Back to the Dev\. Then every check runs again\./, "the caption beside the loop");
    assert.equal(text(div).split("Didn't pass?").length, 2, "once: not as the legend under the canvas too");
    assert.match(text(div), /Didn't pass\?.*In plain words/, "in the canvas, before the panel");
    await click(node("check:0:security"));
    assert.equal(sheet(), null, "no modal");
    assert.equal(panel()?.getAttribute("aria-label"), "Security");
    assert.equal(document.activeElement?.textContent, "Security", "focus on its heading");
    await act(async () => void panel()!.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })));
    assert.equal(panel(), null);
    assert.match(text(div), /Tap anything on the flow to change it/);
  } finally {
    xl = false;
    await unmount();
  }
});

test("In plain words: in the side panel at xl while nothing is picked, under the graph below it; the Designer's panel lights its job", async () => {
  noProposal();
  labels();
  width = 880;
  xl = true;
  const log = [{ at: "2026-12-08T10:00:00Z", by: "user", before: { steps: DEFAULT }, after: { steps: setDesign(DEFAULT, true) } }];
  api.loftflow = async () => view(setDesign(DEFAULT, true), log);
  let r = await render(h(LoftFlowCard, { project: "loft" }));
  try {
    const list = () => r.div.querySelector("[data-plain]");
    assert.ok(list()!.closest(".border-l"), "in the side panel");
    assert.equal(r.div.querySelectorAll("[data-plain]").length, 1, "once");
    assert.deepEqual([...list()!.querySelectorAll("ol > li")].map((li) => text(li).slice(0, 14)), ["1DesignThe Des", "2BuildThe Dev ", "3CheckQA revie", "4Code ReviewTh"]);
    assert.match(text(list()!), /Security is skipped: no agent on this team has that role\./, "the team has no Security agent");
    await click(node("check:0:designer"));
    assert.equal(list(), null, "a pick swaps the list for its panel");
    assert.match(text(panel()!), /In this flowBefore the build: draws the mockups for UI tickets\.After the build: reviews the built screens of UI tickets\./);
    const lit = [...panel()!.querySelectorAll("li")].filter((li) => li.querySelector(".bg-accent")).map(text);
    assert.deepEqual(lit, ["After the build: reviews the built screens of UI tickets."], "the tapped node's job is lit");
    await act(async () => void panel()!.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })));
    assert.ok(list(), "closing it brings the list back");
  } finally {
    xl = false;
    await r.unmount();
  }
  width = 358;
  api.loftflow = async () => view(DEFAULT, log);
  r = await render(h(LoftFlowCard, { project: "loft" }));
  const list = r.div.querySelector("[data-plain]")!;
  assert.ok(list.parentElement!.className.includes("max-w-[560px]"), "under the graph, 560 wide at most");
  assert.match(text(r.div), /Didn't pass\?.*In plain words.*no Lead to draft.*Changes/, "after the legend, before the describe box");
  const off = list.querySelector("ol > li")!;
  assert.equal(text(off), "DesignOffNo mockups: the Dev builds from the ticket.", "the Design step off: dimmed, no number");
  assert.doesNotMatch(text(list), /Tap anything/, "no hint under the graph: the card's description says it");
  await r.unmount();
});

test("a Lead's proposal waiting in Needs you takes the graph's place, read-only with its marks, until it's approved here", async () => {
  width = 880;
  const proposed = addCheckStep(removeStep(removeRole(setLabel(setDesign(DEFAULT, true), 2, "qa", "backend"), 2, "security"), 3), "security");
  let waiting = true;
  api.needsYouList = async () => ({
    items: waiting
      ? [
          { id: "loftflow:7", type: "loftflow", title: "Security after QA", text: "Security fails less when QA has passed.", reason: "", agent: { id: "lead", name: "Loft Lead" }, loftflow: { id: 7, project: "loft", now: { steps: DEFAULT }, proposed: { steps: proposed }, stale: true, roles: ROLES, lead_avatar: null } },
          { id: "loftflow:8", type: "loftflow", title: "Another project", agent: null, loftflow: { id: 8, project: "acme", now: { steps: DEFAULT }, proposed: { steps: DEFAULT }, stale: false, roles: ROLES, lead_avatar: null } },
        ]
      : [],
  });
  let shown = view(DEFAULT);
  api.loftflow = async () => shown;
  const decided: unknown[] = [];
  api.decideLoftflow = async (id: number, d: string) => (decided.push([id, d]), (waiting = false), (shown = view(proposed)));
  xl = true;
  const { div, unmount } = await render(h(LoftFlowCard, { project: "loft" }));
  xl = false;
  await act(async () => {});
  const banner = div.querySelector("[data-loftflow-proposal]")!;
  assert.match(text(banner), /Loft LeadLoftFlow changeSecurity after QASecurity fails less when QA has passed\.You changed the LoftFlow after the Lead proposed this\./);
  assert.deepEqual(
    all('ol[aria-label="LoftFlow"] [role="group"], ol[aria-label="LoftFlow"] ul').map((g) => g.getAttribute("aria-label")),
    ["Designer, Sketch, changed", "Dev, Forge", "Check · all at once", "QA, Probe, changed", "Designer, Sketch", "Security, no one on the team, skipped, removed", "Check, new", "Security, no one on the team, skipped", "Code reviewer, Reader, removed"],
  );
  assert.match(steps(div)[2], /backend tickets only/, "the new label on its edge");
  assert.equal(div.querySelector("[data-pick]"), null, "nothing to tap");
  assert.doesNotMatch(text(div), /Tap anything/, "and nothing says to");
  assert.match(text(div), /A change is waitingThis is the flow the Lead proposes\. Approve or reject it above, then tap anything to change the flow\./, "the pane at xl");
  // The plain words under it describe the proposed flow: Design on, Security in a step of its own, no Code Review.
  assert.match(text(div.querySelector("[data-plain]")!), /^In plain words1DesignThe Designer draws.*3CheckQA reviews tickets labelled backend.*4CheckNo agent on this team does this check\.Security is skipped.*Code ReviewOffNobody reads the whole change/);
  assert.equal(button("+ Add a check step"), undefined);

  await click(button("Approve"));
  await act(async () => {});
  assert.deepEqual(decided, [[7, "approve"]]);
  assert.match(text(document.body), /LoftFlow updated/);
  assert.equal(div.querySelector("[data-loftflow-proposal]"), null, "the marks go");
  assert.ok(node("check:1:security"), "and the flow is editable again");
  await unmount();
});

// ---- Start from a template or a description (#1033) ----
const LEAD = { id: "lead", name: "Loft Lead", avatar: { svg: "<svg/>" } };
const typeIn = (el: Element, v: string) =>
  act(async () => {
    Object.getOwnPropertyDescriptor(dom.window.HTMLTextAreaElement.prototype, "value")!.set!.call(el, v);
    el.dispatchEvent(new dom.window.Event("input", { bubbles: true }));
  });
const emit = (e: object) => act(async () => stream!.onmessage!({ data: JSON.stringify(e) }));
const cards = (div: Element) => [...div.querySelectorAll("[data-start] li > button")];
const templates = (div: Element) => cards(div).map((b) => `${text(b)}${b.getAttribute("aria-pressed") === "true" ? " (now)" : ""}`);

test("a flow never changed opens on the templates; one tap puts a template in the draft and closes them", async () => {
  noProposal();
  width = 358;
  let shown = view(DEFAULT);
  api.loftflow = async () => shown;
  const saved: FlowStep[][] = [];
  api.setLoftflow = async (_: string, s: FlowStep[]) => (saved.push(s), (shown = view(s, [{ at: "2026-12-08T10:00:00Z", by: "user", before: { steps: DEFAULT }, after: { steps: s } }])));
  const { div, unmount } = await render(h(LoftFlowCard, { project: "loft" }));
  await act(async () => {});
  assert.match(text(div.querySelector("[data-start]")!), /^How should tickets travel\?Pick a flow to start from\./);
  assert.deepEqual(templates(div), [
    "→↩ back to the DevQuickThe Dev builds, one reviewer looks.DesignNo mockups, and nobody reviews the screens.",
    "→→↩ back to the DevCarefulMost teamsThree checks at once, then a final look.DesignThe Designer reviews the built screens. (now)",
    "→→→↩ back to the DevFull teamDesign first, then everyone checks.DesignMockups first, then the Designer reviews the built screens.",
  ]);
  // Each drawn small: a column of stickers per step that runs (the Security role has no agent: a dashed circle).
  const mini = (i: number) => [...cards(div)[i].querySelectorAll("span[aria-hidden] > span > span.flex-col")].map((c) => c.children.length);
  assert.deepEqual([mini(0), mini(1), mini(2)], [[1, 1], [1, 3, 1], [1, 1, 3, 1]]);
  assert.equal(button("Careful").getAttribute("aria-expanded"), "true", "the card's button says which template it is");
  assert.match(text(div), /no Lead to draft a flow from your words\. Pick a template to change it\./, "no Lead: it says so, the templates stay");

  md = true;
  try {
    await click(cards(div)[0]);
    await act(async () => {});
    assert.equal(sheet(), null, "no question");
    assert.deepEqual(saved, [], "only the draft");
    assert.equal(div.querySelector("[data-start]"), null, "the templates close");
    assert.equal(barWords(), "Unsaved changes · Used the Quick template");
    assert.equal(button("Quick").getAttribute("aria-expanded"), "false", "the button names the draft's template");
    assert.doesNotMatch(text(document.body), /Undo/);
    await saveDraft();
    assert.deepEqual(saved, [[DEFAULT[0], DEFAULT[1], DEFAULT[3]]]);
    assert.match(text(div), /ChangesYou removed the check step with QA, Security, Designer/, "one line in Changes");
  } finally {
    md = false;
    await unmount();
  }
});

test("a template asks only over unsaved hand edits: Cancel keeps them, Use replaces them; over a saved change or another template it doesn't ask", async () => {
  noProposal();
  width = 880;
  md = true;
  const mine = removeRole(DEFAULT, 2, "qa");
  let shown = view(mine, [{ at: "2026-12-08T10:00:00Z", by: "user", before: { steps: DEFAULT }, after: { steps: mine } }]);
  api.loftflow = async () => shown;
  const saved: FlowStep[][] = [];
  api.setLoftflow = async (_: string, s: FlowStep[]) => (saved.push(s), (shown = { ...shown, flow: { steps: s } }));
  const { div, unmount } = await render(h(LoftFlowCard, { project: "loft" }));
  try {
    await act(async () => {});
    assert.equal(div.querySelector("[data-start]"), null, "closed on a changed flow");
    // The saved flow is the user's own, but nothing unsaved: no question.
    await click(button("Templates"));
    await click(cards(div)[2]);
    assert.equal(sheet(), null);
    assert.ok(button("Full team"));
    // A draft that is a template: another one replaces nothing of the user's.
    await click(button("Full team"));
    await click(cards(div)[0]);
    assert.equal(sheet(), null);
    assert.equal(barWords(), "Unsaved changes · Used the Quick template", "the pick replaces the one before");

    // A hand edit on top: the button reads Templates, and a pick asks.
    await click(node("final_review:0:code_reviewer"));
    await click(sheet()!.querySelector('[role="switch"]')!);
    await click(button("Close"));
    assert.equal(barWords(), "Unsaved changes · Used the Quick template, removed the Code Review");
    await click(button("Templates"));
    await click(cards(div)[2]);
    const dialog = sheet()!;
    assert.equal(dialog.getAttribute("aria-label"), "Use the Full team template?");
    assert.match(text(dialog), /It replaces your unsaved changes\./);
    await click(button("Cancel"));
    assert.equal(barWords(), "Unsaved changes · Used the Quick template, removed the Code Review", "Cancel keeps the draft");
    assert.ok(div.querySelector("[data-start]"), "and the templates");
    await click(cards(div)[2]);
    await click(button("Use Full team"));
    assert.equal(barWords(), "Unsaved changes · Used the Full team template");
    assert.deepEqual(saved, []);
  } finally {
    md = false;
    await unmount();
  }
});

test("the server's key order still finds the template: it's marked, the button names it, and another one doesn't ask", async () => {
  noProposal();
  width = 880;
  // serde_json sends each object's keys sorted: {kind, on, roles} and {label, role}, not the templates' order.
  const sorted = (v: unknown): any =>
    Array.isArray(v) ? v.map(sorted) : v && typeof v === "object" ? Object.fromEntries(Object.entries(v).sort(([a], [b]) => (a < b ? -1 : 1)).map(([k, x]) => [k, sorted(x)])) : v;
  let shown = sorted(view(DEFAULT));
  assert.deepEqual(Object.keys(shown.flow.steps[0]), ["kind", "on", "roles"], "the stub sends the server's order");
  api.loftflow = async () => shown;
  const saved: FlowStep[][] = [];
  api.setLoftflow = async (_: string, s: FlowStep[]) => (saved.push(s), (shown = sorted(view(s, [{ at: "2026-12-08T10:00:00Z", by: "user", before: { steps: DEFAULT }, after: { steps: s } }]))));
  const { div, unmount } = await render(h(LoftFlowCard, { project: "loft" }));
  await act(async () => {});
  assert.equal(cards(div)[1].getAttribute("aria-pressed"), "true", "the default flow is Careful");
  assert.ok(button("Careful"), "and the button says so");
  await click(cards(div)[0]);
  await saveDraft();
  assert.equal(saved.length, 1);
  assert.equal(bar(), null, "the server's copy of the draft is the same flow: nothing unsaved");
  assert.ok(button("Quick"), "after the save, the button names Quick");
  await click(button("Quick"));
  assert.equal(cards(div)[0].getAttribute("aria-pressed"), "true", "and Quick is marked");
  await click(cards(div)[2]);
  await act(async () => {});
  assert.equal(sheet(), null, "a template's own flow doesn't ask");
  assert.ok(bar());
  await unmount();
});

test("a description reaches the Lead: the graph says it's drafting, then shows the draft marked, and Approve saves it", async () => {
  width = 880;
  let waiting: any[] = [];
  api.needsYouList = async () => ({ items: waiting });
  const mine = removeRole(DEFAULT, 2, "qa");
  let shown: LoftFlowView = { ...view(mine, [{ at: "2026-12-08T10:00:00Z", by: "user", before: { steps: DEFAULT }, after: { steps: mine } }]), lead: LEAD };
  api.loftflow = async () => shown;
  const sent: unknown[] = [];
  let answer = later<{ lead: typeof LEAD }>();
  api.draftLoftflow = (project: string, words: string) => (sent.push([project, words]), answer.promise);
  const { div, unmount } = await render(h(LoftFlowCard, { project: "loft" }));
  await act(async () => {});
  const box = div.querySelector("textarea")!;
  assert.equal(box.getAttribute("placeholder"), "Describe a change, like “Security only for login tickets”", "under the graph");
  assert.equal((button("Draft my flow") as HTMLButtonElement).disabled, true, "nothing to send yet");

  // A failed send says so in one line and keeps the words.
  await typeIn(box, "Security only on login tickets");
  await click(button("Draft my flow"));
  await act(async () => answer.reject(new Error("the server didn't answer")));
  assert.match(text(div), /Couldn't send it to Loft Lead: the server didn't answer/);
  assert.equal((div.querySelector("textarea") as HTMLTextAreaElement).value, "Security only on login tickets");

  answer = later();
  await click(button("Draft my flow"));
  assert.equal(button("Draft my flow").getAttribute("aria-busy"), "true", "the button breathes until the server answers");
  await act(async () => answer.resolve({ lead: LEAD }));
  assert.deepEqual(sent, [["loft", "Security only on login tickets"], ["loft", "Security only on login tickets"]]);
  const line = div.querySelector("[data-drafting]")!;
  assert.match(text(line), /✻.*Loft Lead is drafting your flow…/);
  assert.equal(line.querySelector(".truncate"), null, "the whole sentence shows on a phone: it wraps under the clock");
  assert.ok(line.querySelector(".animate-star, [class*='animate-star']"), "the ✻ turns: never a frozen screen");
  assert.equal((div.querySelector("textarea") as HTMLTextAreaElement).disabled, true, "one draft at a time");

  // The Lead's proposal comes back: marked on the graph, approved here.
  const proposed = addCheckStep(mine, "qa");
  waiting = [{ id: "loftflow:9", type: "loftflow", title: "QA after Security", text: "You asked for it.", agent: { id: "lead", name: "Loft Lead" }, loftflow: { id: 9, project: "loft", now: { steps: mine }, proposed: { steps: proposed }, stale: false, roles: ROLES, lead_avatar: null } }];
  await emit({ type: "needs_you", count: 1, urgent: 0, new: 1, new_urgent: 0, ids: ["loftflow:9"] });
  await act(async () => {});
  assert.equal(div.querySelector("[data-drafting]"), null);
  assert.match(text(div.querySelector("[data-loftflow-proposal]")!), /QA after Security/);
  assert.ok(all('ol[aria-label="LoftFlow"] ul').some((u) => u.getAttribute("aria-label") === "Check, new"), "the new step marked");
  const decided: unknown[] = [];
  api.decideLoftflow = async (id: number, d: string) => (decided.push([id, d]), (waiting = []), (shown = { ...shown, flow: { steps: proposed } }));
  await click(button("Approve"));
  await act(async () => {});
  assert.deepEqual(decided, [[9, "approve"]]);
  assert.equal(div.querySelector("[data-loftflow-proposal]"), null);
  assert.equal(div.querySelectorAll('ol[aria-label="LoftFlow"] > li[data-kind="check"]').length, 2, "the draft is the flow now");
  await unmount();
});

test("a Lead's run that ends without a draft says so in one line, with its chat", async () => {
  width = 880;
  api.needsYouList = async () => ({ items: [] });
  api.loftflow = async () => ({ ...view(DEFAULT), lead: LEAD });
  api.draftLoftflow = async () => ({ lead: LEAD });
  const { div, unmount } = await render(h(LoftFlowCard, { project: "loft" }));
  await act(async () => {});
  assert.equal(div.querySelector("textarea")!.getAttribute("placeholder"), "e.g. Check the design first, and have Security look only at login and payments.", "in the start screen");
  assert.match(text(div.querySelector("[data-start]")!), /or describe it/);
  await typeIn(div.querySelector("textarea")!, "Design first");
  await click(button("Draft my flow"));
  await act(async () => {});
  assert.equal(div.querySelector("[data-start]"), null, "the graph shows the wait");
  await emit({ type: "agent_updated", agent: { id: "lead", running: true } });
  await emit({ type: "agent_updated", agent: { id: "lead", running: false } });
  // Another run of the Lead's starting right after isn't an end.
  await emit({ type: "agent_updated", agent: { id: "lead", running: true } });
  await act(() => new Promise((r) => setTimeout(r, 2100)));
  assert.ok(div.querySelector("[data-drafting]"));
  await emit({ type: "agent_updated", agent: { id: "lead", running: false } });
  await act(() => new Promise((r) => setTimeout(r, 2100)));
  assert.equal(div.querySelector("[data-drafting]"), null);
  const fail = all('[role="alert"]').find((a) => /stopped/.test(text(a)))!;
  assert.equal(text(fail), "Loft Lead stopped without a draft. Open Loft Lead's chat");
  assert.equal(fail.querySelector("a")!.getAttribute("href"), "/agents/lead");
  assert.equal((div.querySelector("textarea") as HTMLTextAreaElement).disabled, false, "it can be sent again");
  await unmount();
});

// ---- The draft beside Live, Describe, a proposal and leaving (#1186) ----

test("Live shows the saved flow while a draft exists, with a line; Edit and Live switch without asking and the bar stays", async () => {
  noProposal();
  width = 880;
  api.loftflow = async () => view(DEFAULT);
  api.liveWork = async () => ({ deliveries: [], outside: [], idle: [] });
  api.agents = async () => [];
  // From md up, Live draws its graph beside the tickets.
  md = true;
  const { div, unmount } = await render(h(LoftFlowCard, { project: "loft" }));
  await click(node("check:0:qa"));
  await click(button("Remove from Check"));
  assert.doesNotMatch(steps(div)[2], /QA/);
  await click(button("Live"));
  await act(async () => {});
  assert.equal(sheet(), null, "no question");
  assert.match(steps(div)[2], /QA/, "Live draws the saved flow");
  assert.match(text(div), /Showing the saved flow\. Your changes aren't saved yet\./);
  assert.ok(bar(), "the bar stays");
  await click(button("Edit"));
  assert.doesNotMatch(steps(div)[2], /QA/, "back to the draft");
  assert.doesNotMatch(text(div), /Showing the saved flow/);
  await click(button("Discard"));
  await click(button("Live"));
  assert.doesNotMatch(text(div), /Showing the saved flow/, "no draft, no line");
  md = false;
  await unmount();
});

test("Describe a change is off during a draft, and a proposal that arrives meanwhile waits behind its line until Save", async () => {
  width = 880;
  let waiting: any[] = [];
  api.needsYouList = async () => ({ items: waiting });
  let shown: LoftFlowView = { ...view(DEFAULT, [{ at: "2026-12-08T10:00:00Z", by: "user", before: { steps: DEFAULT }, after: { steps: DEFAULT } }]), lead: LEAD };
  api.loftflow = async () => shown;
  const saved: FlowStep[][] = [];
  api.setLoftflow = async (_: string, s: FlowStep[]) => (saved.push(s), (shown = { ...shown, flow: { steps: s } }));
  api.draftLoftflow = async () => ({ lead: LEAD });
  const { div, unmount } = await render(h(LoftFlowCard, { project: "loft" }));
  await act(async () => {});
  // The Lead drafts; the user edits meanwhile.
  await typeIn(div.querySelector("textarea")!, "Security only on login tickets");
  await click(button("Draft my flow"));
  await click(node("check:0:qa"));
  await click(button("Remove from Check"));
  const box = div.querySelector("textarea")!;
  assert.equal(box.disabled, true);
  assert.equal(box.getAttribute("placeholder"), "Save or discard your changes first.");
  assert.ok(box.closest(".opacity-55"), "dimmed");

  const proposed = setLabel(DEFAULT, 2, "security", "login");
  waiting = [{ id: "loftflow:9", type: "loftflow", title: "Security on login", text: "You asked for it.", agent: { id: "lead", name: "Loft Lead" }, loftflow: { id: 9, project: "loft", now: { steps: DEFAULT }, proposed: { steps: proposed }, stale: false, roles: ROLES, lead_avatar: { svg: "<svg/>" } } }];
  await emit({ type: "needs_you", count: 1, urgent: 0, new: 1, new_urgent: 0, ids: ["loftflow:9"] });
  await act(async () => {});
  const line = div.querySelector("[data-proposal-waits]")!;
  assert.equal(text(line), "Loft Lead proposed a change. Save or discard yours to see it.");
  assert.ok(line.querySelector("svg, [class*='sticker'], span"), "with the Lead's sticker");
  assert.equal(div.querySelector("[data-loftflow-proposal]"), null, "the draft stays on the graph");
  assert.doesNotMatch(steps(div)[2], /QA/);

  // After Save, today's banner, stale now.
  waiting = [{ ...waiting[0], loftflow: { ...waiting[0].loftflow, stale: true } }];
  await saveDraft();
  await act(async () => {});
  assert.equal(saved.length, 1);
  assert.equal(div.querySelector("[data-proposal-waits]"), null);
  assert.match(text(div.querySelector("[data-loftflow-proposal]")!), /Security on login.*You changed the LoftFlow after the Lead proposed this\./);
  await unmount();
});

test("leaving with unsaved changes asks: Esc and Keep editing stay, Discard changes leaves; a reload gets the browser's prompt", async () => {
  noProposal();
  width = 880;
  api.loftflow = async () => view(DEFAULT);
  const { createMemoryRouter, RouterProvider, Link } = router;
  const page = createMemoryRouter([
    { path: "/settings", element: h("div", null, h(Link, { to: "/agents" }, "Agents"), h(LoftFlowCard, { project: "loft" })) },
    { path: "/agents", element: h("p", null, "The agents") },
  ], { initialEntries: ["/agents", "/settings"], initialIndex: 1 });
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  await act(async () => root.render(h(RouterProvider, { router: page })));
  await act(async () => {});
  const link = () => all("a").find((a) => a.textContent === "Agents")!;
  const unload = () => {
    const e = new dom.window.Event("beforeunload", { cancelable: true });
    window.dispatchEvent(e);
    return e.defaultPrevented;
  };
  assert.equal(unload(), false, "nothing unsaved: no prompt");

  await click(node("check:0:qa"));
  await click(button("Remove from Check"));
  assert.equal(unload(), true, "the browser's own prompt");
  await click(link());
  const dialog = sheet()!;
  assert.equal(dialog.getAttribute("aria-label"), "Leave without saving?");
  assert.match(text(dialog), /Your changes to the LoftFlow aren't saved\.Discard changesKeep editing/);
  assert.ok(button("Keep editing").className.includes("btn-primary"));
  await act(async () => void dialog.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })));
  assert.equal(sheet(), null);
  assert.equal(page.state.location.pathname, "/settings", "Esc keeps editing");
  assert.ok(bar());
  // Back asks too.
  await act(async () => void page.navigate(-1));
  assert.equal(sheet()?.getAttribute("aria-label"), "Leave without saving?");
  await click(button("Keep editing"));
  assert.equal(page.state.location.pathname, "/settings");
  await click(link());
  await click(button("Discard changes"));
  await act(async () => {});
  assert.equal(page.state.location.pathname, "/agents");
  assert.match(text(div), /The agents/);
  assert.equal(unload(), false, "gone with the card");
  await act(async () => (root.unmount(), div.remove()));
});
