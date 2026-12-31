// A project's LoftFlow (ADR 0009) and the editor's list operations on it. Each operation returns a new list of steps
// and keeps the fixed shape the backend checks: the Design step first, the Build, the check steps, the final review last.
import type { Avatar } from "./api";

export type StepKind = "design" | "build" | "check" | "final_review";
export type StepRole = { role: string; label?: string };
export type FlowStep = { kind: StepKind; roles: StepRole[]; on: boolean };
/** A role a step can have, as the user sees it, with the agents a Delivery wakes in it by the team rule (null: a step
 *  skips it): the first one's `id` and face, every one's name and every one's id in `ids`. When they depend on the
 *  group delivering, `agent` has every group's (each name with its group) and `groups` each group's. */
export type FlowAgent = { id: string; ids: string[]; name: string; avatar: Avatar };
export type FlowRole = { role: string; label: string; agent: FlowAgent | null; groups?: { group: string; agent: FlowAgent | null }[] | null };
/** `note`: an approved Lead's proposal's reason (`by` is "lead"), or the group a project's own flow came from or went back
 *  to (#1188). */
export type FlowLogEntry = { at: string; by: string; before: { steps: FlowStep[] } | null; after: { steps: FlowStep[] } | null; note?: string };
/** `lead`: the project's (or the group's) Lead, who drafts a flow from a description (none: the describe box says
 *  so). A group's (#1187) has `group`, and the projects that `follows` it and those with their `own` flow; `default`
 *  there means the group has no flow yet. */
export type LoftFlowView = {
  project?: string; group?: string; flow: { steps: FlowStep[] }; default: boolean; log: FlowLogEntry[]; roles: FlowRole[]; lead?: { id: string; name: string; avatar: Avatar } | null;
  follows?: string[]; own?: string[];
  /** A project's (#1188): whether it has its own flow, and the flows of the groups working in it that have one. With
   *  none of its own it follows them. */
  own_flow?: boolean; group_flows?: { group: string; flow: { steps: FlowStep[] } }[];
};

/** The roles a check step and the final review take. */
export const CHECK_ROLES = ["qa", "security", "designer", "code_reviewer"];

const NAME: Record<StepKind, string> = { design: "Design", build: "Build", check: "Check", final_review: "Code Review" };

/** A step's name: the final review is the Code Review while the Code reviewer does it alone. */
export const stepName = (s: Pick<FlowStep, "kind" | "roles">) => (s.kind === "final_review" && s.roles.some((r) => r.role !== "code_reviewer") ? "Final review" : NAME[s.kind]);

/** The first and last index check steps can take: right after the Build, up to before the Code Review. */
export function checkRange(steps: FlowStep[]): [number, number] {
  const first = steps.findIndex((s) => s.kind === "build") + 1;
  const end = steps[steps.length - 1]?.kind === "final_review" ? steps.length - 2 : steps.length - 1;
  return [first, end];
}

const at = (steps: FlowStep[], i: number, f: (s: FlowStep) => FlowStep) => steps.map((s, j) => (j === i ? f(s) : s));
/** The Design step, off: the Designer only on UI tickets. */
export const DESIGN: FlowStep = { kind: "design", roles: [{ role: "designer", label: "ui" }], on: false };

/** Turns the Design step on or off; turned on in a flow with none (a proposal dropped it), it goes back first. */
export const setDesign = (steps: FlowStep[], on: boolean): FlowStep[] =>
  steps.some((s) => s.kind === "design") ? steps.map((s) => (s.kind === "design" ? { ...s, on } : s)) : on ? [{ ...DESIGN, on }, ...steps] : steps;

/** Moves the check step at `from` to `to`, kept among the check steps. */
export function moveStep(steps: FlowStep[], from: number, to: number): FlowStep[] {
  const [first, last] = checkRange(steps);
  if (steps[from]?.kind !== "check") return steps;
  to = Math.min(Math.max(to, first), last);
  const next = [...steps];
  next.splice(to, 0, ...next.splice(from, 1));
  return next;
}

/** Removes a check step or the Code Review; the Design and the Build stay. */
export const removeStep = (steps: FlowStep[], i: number) => (steps[i] && ["check", "final_review"].includes(steps[i].kind) ? steps.filter((_, j) => j !== i) : steps);

/** A new check step after the others, starting with `role`, so a step is never empty. */
export function addCheckStep(steps: FlowStep[], role: string): FlowStep[] {
  const [, last] = checkRange(steps);
  const next = [...steps];
  next.splice(last + 1, 0, { kind: "check", roles: [{ role }], on: true });
  return next;
}

export const addFinalReview = (steps: FlowStep[]): FlowStep[] =>
  steps.some((s) => s.kind === "final_review") ? steps : [...steps, { kind: "final_review", roles: [{ role: "code_reviewer" }], on: true }];

export const addRole = (steps: FlowStep[], i: number, role: string) =>
  at(steps, i, (s) => (s.roles.some((r) => r.role === role) ? s : { ...s, roles: [...s.roles, { role }] }));

/** Removes `role` from the check step or the final review at `i`; its last role removes the step. */
export function removeRole(steps: FlowStep[], i: number, role: string): FlowStep[] {
  if (!["check", "final_review"].includes(steps[i]?.kind)) return steps;
  const roles = steps[i].roles.filter((r) => r.role !== role);
  return roles.length ? at(steps, i, (s) => ({ ...s, roles })) : removeStep(steps, i);
}

/** Limits `role` in the step at `i` to tickets labelled `label` (in the final review, to specs with one); none runs it on
 *  every one. */
export const setLabel = (steps: FlowStep[], i: number, role: string, label: string | null) =>
  at(steps, i, (s) => ({ ...s, roles: s.roles.map((r) => (r.role !== role ? r : label ? { role, label } : { role })) }));

/** The roles a step can still take: the check roles not in it yet. */
export const missingRoles = (step: FlowStep | null) => CHECK_ROLES.filter((r) => !step?.roles.some((x) => x.role === r));

/** A flow as JSON with each object's keys sorted: the server sends them in another order than the app writes them. */
const canon = (v: unknown) =>
  JSON.stringify(v, (_, x) => (x && typeof x === "object" && !Array.isArray(x) ? Object.fromEntries(Object.entries(x).sort(([a], [b]) => (a < b ? -1 : 1))) : x));
/** Whether two flows (or steps) are the same, whatever order their keys come in. */
export const same = (a: unknown, b: unknown) => canon(a) === canon(b);

/** What one change did to a step's roles, as "added QA to Check"; null when it's more than one. */
function roleChange(was: FlowStep, now: FlowStep, roleName: (role: string) => string): string | null {
  const final = now.kind === "final_review";
  const step = final ? "the final review" : "Check";
  const added = now.roles.filter((r) => !was.roles.some((x) => x.role === r.role));
  const removed = was.roles.filter((r) => !now.roles.some((x) => x.role === r.role));
  if (added.length === 1 && !removed.length) return `added ${roleName(added[0].role)} to ${step}`;
  if (removed.length === 1 && !added.length) return `removed ${roleName(removed[0].role)} from ${step}`;
  const relabelled = now.roles.find((r) => was.roles.some((x) => x.role === r.role && x.label !== r.label));
  if (!relabelled || added.length || removed.length) return null;
  const { role, label } = relabelled;
  return `put ${roleName(role)} in ${step} ${label ? (final ? `only on specs with ${label} tickets` : `only on ${label} tickets`) : final ? "on every spec" : "on every ticket"}`;
}

/** What one change did, as "added Designer to Check": one line of the draft bar, or of a saved change. A template that changes
 *  more than one part of the flow (the Design step, the check steps, the final review) is "used the Quick template". */
export function describeChange(before: FlowStep[], after: FlowStep[], roleName: (role: string) => string = (r) => r): string {
  const list = (s: FlowStep) => s.roles.map((r) => roleName(r.role)).join(", ");
  const design = (f: FlowStep[]) => f.find((s) => s.kind === "design")?.on ?? false;
  const review = (f: FlowStep[]) => f.find((s) => s.kind === "final_review");
  const checks = (f: FlowStep[]) => f.filter((s) => s.kind === "check");
  const template = templateOf(after);
  const parts = [design(before) !== design(after), !same(review(before), review(after)), !same(checks(before), checks(after))].filter(Boolean).length;
  if (template && parts > 1) return `used the ${template.name} template`;
  if (design(before) !== design(after)) return `turned the Design step ${design(after) ? "on" : "off"}`;
  const [was, now] = [review(before), review(after)];
  const reviewName = (s: FlowStep) => (stepName(s) === NAME.final_review ? "the Code Review" : `the final review with ${list(s)}`);
  if (now && !was) return `added ${reviewName(now)}`;
  if (was && !now) return `removed ${reviewName(was)}`;
  if (was && now && !same(was, now)) return (same(checks(before), checks(after)) && roleChange(was, now, roleName)) || "changed the LoftFlow";
  const b = before.filter((s) => s.kind === "check");
  const a = after.filter((s) => s.kind === "check");
  const differs = (i: number) => !same(b[i], a[i]);
  const without = (f: FlowStep[], i: number) => f.filter((_, j) => j !== i);
  if (a.length === b.length + 1) {
    const i = a.findIndex((_, j) => differs(j));
    if (same(without(a, i), b)) return `added a check step with ${list(a[i])}`;
  }
  if (a.length === b.length - 1) {
    const i = b.findIndex((_, j) => differs(j));
    if (same(without(b, i), a)) return `removed the check step with ${list(b[i])}`;
  }
  if (a.length === b.length) {
    const sorted = (f: FlowStep[]) => f.map(canon).sort();
    if (same(sorted(a), sorted(b)) && !same(a, b)) return "reordered the check steps";
    const i = a.findIndex((_, j) => differs(j));
    const words = i >= 0 && same(without(a, i), without(b, i)) && roleChange(b[i], a[i], roleName);
    if (words) return words;
  }
  return template ? `used the ${template.name} template` : "changed the LoftFlow";
}

/** A line of the change log: who did what. */
export function changeLine(e: FlowLogEntry, roleName?: (role: string) => string): string {
  if (e.by === "lead") return `Lead's proposal, approved by you: "${e.note ?? ""}"`;
  const who = e.by === "user" ? "You" : e.by;
  // A project's own flow removed, its note naming the group it follows from then on (#1188); a group's flow removed (#1187).
  if (!e.after) return e.note ? `${who} made it follow ${e.note}'s flow` : `${who} removed the flow`;
  // A project's first flow of its own, copied from the group's it followed (#1188).
  if (e.note) return `${who} gave it its own flow, from ${e.note}'s${same(e.before?.steps ?? [], e.after.steps) ? "" : `, and ${describeChange(e.before?.steps ?? [], e.after.steps, roleName)}`}`;
  return `${who} ${describeChange(e.before?.steps ?? [], e.after?.steps ?? [], roleName)}`;
}

/** A Lead's proposed LoftFlow, as its Needs you item carries it: the flow now, the proposed one, and whether the user
 *  changed the flow after the Lead proposed. A group's (#1189) has `group` and how many `projects` follow it, and an
 *  empty `project`; a project's that follows its group names the group in `follows`. */
export type FlowProposal = {
  id: number;
  project: string;
  group?: string;
  projects?: number;
  follows?: string | null;
  now: { steps: FlowStep[] };
  proposed: { steps: FlowStep[] };
  stale: boolean;
  roles: FlowRole[];
  lead_avatar: Avatar | null;
};

/** A proposal's chip: "LoftFlow change", with the group's name on a group's. */
export const proposalChip = (p: FlowProposal) => (p.group ? `LoftFlow change · ${p.group}` : "LoftFlow change");

/** The line under a proposal's title: what approving reaches, a group's projects or a following project's own flow. */
export function proposalReach(p: FlowProposal): string | null {
  if (p.group) return `For ${p.group}'s ${p.projects ?? 0} ${p.projects === 1 ? "project" : "projects"}`;
  if (p.follows) return `Approving gives ${p.project} its own flow.`;
  return null;
}

/** Whether a Needs you item is the proposal a LoftFlow card shows: its group's, or its project's. */
export const proposalFor = (p: FlowProposal | null | undefined, project: string, group?: string) => !!p && (group ? p.group === group : !p.group && p.project === project);

/** The steps a read-only list shows: those that run (the Design step only when it's on). */
export const runningSteps = (steps: FlowStep[]) => steps.filter((s) => s.on);

// ---- The agent graph (#1032): the flow as rows top to bottom, one node per role. ----

/** Beside a Lead's proposal: what it does to a node or a whole step. */
export type Mark = "new" | "changed" | "removed";
export type GraphRole = { role: string; label?: string; mark?: Mark };
/** A row of the graph: one step. `on` false: a ghost node (the Design step off or gone, or no Code Review). `n` counts the
 *  check steps (0 for the others); `mark` is a whole step's, on a check frame or a single node. */
export type GraphRow = { kind: StepKind; n: number; on: boolean; roles: GraphRole[]; mark?: Mark };

const CODE_REVIEW: FlowStep = { kind: "final_review", roles: [{ role: "code_reviewer" }], on: false };

/** The rows of a flow: its steps in order, a ghost Design step first when it has none and a ghost Code Review last. */
export function graphRows(steps: FlowStep[]): GraphRow[] {
  let n = 0;
  const rows = steps.map((s): GraphRow => ({ kind: s.kind, n: s.kind === "check" ? n++ : 0, on: s.on, roles: s.roles.map((r) => ({ ...r })) }));
  const design: GraphRow[] = steps.some((s) => s.kind === "design") ? [] : [{ kind: "design", n: 0, on: false, roles: DESIGN.roles }];
  const review: GraphRow[] = steps.some((s) => s.kind === "final_review") ? [] : [{ kind: "final_review", n: 0, on: false, roles: CODE_REVIEW.roles }];
  return [...design, ...rows, ...review];
}

/** The proposed flow's rows marked against the flow now. A check step is matched to one now with the same roles (it
 *  moved: Changed on the frame), else to the next one left in order (its roles New, Removed or, with another label,
 *  Changed); a step with no match is New, and a step the proposal drops is drawn Removed in its old place. The Design
 *  step turned on or off is Changed; the final review's roles are marked like a matched check step's, all New
 *  when it's added and Removed when it's dropped. */
export function proposalRows(now: FlowStep[], proposed: FlowStep[]): GraphRow[] {
  const set = (s: FlowStep) => s.roles.map((r) => r.role).sort().join();
  const before = now.filter((s) => s.kind === "check");
  const after = proposed.filter((s) => s.kind === "check");
  /** A step's roles against those it had, the dropped ones last. */
  const marked = (was: FlowStep, s: FlowStep): GraphRole[] => [
    ...s.roles.map((r): GraphRole => {
      const old = was.roles.find((x) => x.role === r.role);
      return { ...r, mark: !old ? "new" : old.label !== r.label ? "changed" : undefined };
    }),
    ...was.roles.filter((r) => !s.roles.some((x) => x.role === r.role)).map((r): GraphRole => ({ ...r, mark: "removed" })),
  ];
  const pair = new Map<number, number>();
  after.forEach((s, i) => {
    const j = before.findIndex((b, k) => ![...pair.values()].includes(k) && set(b) === set(s));
    if (j >= 0) pair.set(i, j);
  });
  after.forEach((_, i) => {
    if (pair.has(i)) return;
    const j = before.findIndex((_, k) => ![...pair.values()].includes(k));
    if (j >= 0) pair.set(i, j);
  });
  const checks: GraphRow[] = after.map((s, i) => {
    const j = pair.get(i);
    if (j === undefined) return { kind: "check", n: i, on: true, roles: s.roles.map((r) => ({ ...r })), mark: "new" };
    const was = before[j];
    return { kind: "check", n: i, on: true, roles: marked(was, s), mark: set(was) === set(s) && i !== j ? "changed" : undefined };
  });
  before.forEach((s, j) => {
    if (![...pair.values()].includes(j)) checks.splice(Math.min(j, checks.length), 0, { kind: "check", n: -1, on: true, roles: s.roles.map((r) => ({ ...r })), mark: "removed" });
  });
  const rows: GraphRow[] = [];
  let pushed = false;
  for (const s of proposed) {
    if (s.kind === "check") {
      if (!pushed) rows.push(...checks);
      pushed = true;
      continue;
    }
    const was = now.find((x) => x.kind === s.kind);
    const mark: Mark | undefined = !was && s.kind !== "build" ? "new" : s.kind === "design" && was && was.on !== s.on ? "changed" : undefined;
    rows.push({ kind: s.kind, n: 0, on: s.on, roles: s.kind === "final_review" && was ? marked(was, s) : s.roles.map((r) => ({ ...r, mark })) });
  }
  if (!pushed) rows.splice(rows.findIndex((r) => r.kind === "final_review") < 0 ? rows.length : rows.findIndex((r) => r.kind === "final_review"), 0, ...checks);
  // A dropped Design step stays in its place, marked removed.
  const design = now.find((s) => s.kind === "design");
  if (design && !proposed.some((s) => s.kind === "design")) rows.unshift({ kind: "design", n: 0, on: design.on, roles: design.roles.map((r) => ({ ...r, mark: "removed" })) });
  if (!proposed.some((s) => s.kind === "final_review")) {
    const was = now.find((s) => s.kind === "final_review");
    rows.push(was ? { kind: "final_review", n: 0, on: true, roles: was.roles.map((r) => ({ ...r, mark: "removed" })) } : { kind: "final_review", n: 0, on: false, roles: CODE_REVIEW.roles });
  }
  return rows;
}

/** Whether a row draws as a frame around its agents: a check step, and the final review unless it's one agent on every spec. */
export const framed = (r: GraphRow) => r.kind === "check" || (r.kind === "final_review" && r.on && (r.roles.length > 1 || !!r.roles[0]?.label));

/** A label condition in words, as its edge says it: "UI tickets only" for `ui`, else the label as the repo spells it; in
 *  the final review "UI specs only", those with such a ticket. */
export const labelWords = (label: string, kind: StepKind = "check") => `${label === "ui" ? "UI" : label} ${kind === "final_review" ? "specs" : "tickets"} only`;

// ---- The flow in plain words (#1049): one sentence per step, from the flow's data. ----

/** A sentence's pieces: words, and a label shown as a chip. */
export type PlainPart = string | { label: string };
/** One step in plain words. `n`: its number among the steps that are on (0 when off). `skipped`: a line per role
 *  nobody on the team has, left out of the sentence. */
export type PlainStep = { kind: StepKind; name: string; on: boolean; n: number; text: PlainPart[]; skipped: string[] };

/** Roles named as a person ("the Designer"); the others read as a team ("QA", "Security"). */
const PERSON = ["dev", "designer", "code_reviewer"];
const upper = (s: string) => s[0].toUpperCase() + s.slice(1);
const and = (names: string[]) => (names.length < 2 ? names.join("") : `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`);

/** The flow as the "In plain words" list says it: every step in order, those switched off (the Design step, no Code
 *  Review) dimmed with what that means, each check step saying who reviews what, and always who looks at the screens. */
export function plainWords(steps: FlowStep[], roles: FlowRole[], group?: string): PlainStep[] {
  const role = (r: string) => roles.find((x) => x.role === r);
  const who = (r: string) => (PERSON.includes(r) ? "the " : "") + (role(r)?.label ?? r);
  const has = (r: string) => !!role(r)?.agent;
  // A group's flow: a project's own agent in the role steps in (#1187).
  const missing = (r: string) =>
    group ? `No ${role(r)?.label ?? r} in ${group}: a project's ${role(r)?.label ?? r} steps in when it has one.` : `${upper(who(r))} is skipped: no agent on this team has that role.`;
  const skippedOf = (s: FlowStep) => s.roles.filter((r) => !has(r.role)).map((r) => missing(r.role));
  // "UI tickets", or "tickets labelled <chip>".
  const tickets = (label: string): PlainPart[] => (label === "ui" ? ["UI tickets"] : ["tickets labelled ", { label }]);
  const verb = (names: string[], one: string, many: string) => `${and(names)} ${names.length > 1 ? many : one}`;

  // A flow with no Design step reads like one with it off, as the graph draws its ghost.
  const design = steps.find((s) => s.kind === "design") ?? DESIGN;
  // Mockups only get drawn when the Design step is on and someone on the team has its role.
  const mockups = design.on && design.roles.some((r) => has(r.role));
  const checks = steps.filter((s) => s.kind === "check");
  const review = steps.find((s) => s.kind === "final_review");
  // A step only checks or reads when someone on the team has one of its roles: Build and the fail line go by those.
  const checked = checks.some((s) => s.roles.some((r) => has(r.role)));
  const reads = !!review && review.roles.some((r) => has(r.role));
  const designerChecks = [...checks, ...(review ? [review] : [])].some((s) => s.roles.some((r) => r.role === "designer" && has(r.role)));
  const fail = " A fail sends it back to the Dev.";

  const check = (s: FlowStep, k: number): PlainPart[] => {
    const on = s.roles.filter((r) => has(r.role));
    const clauses: PlainPart[][] = [];
    const every = on.filter((r) => !r.label && r.role !== "designer").map((r) => who(r.role));
    if (every.length) clauses.push([verb(every, "reviews", "review") + " each ticket after it's built"]);
    const labels = [...new Set(on.filter((r) => r.label && r.role !== "designer").map((r) => r.label!))];
    for (const l of labels) clauses.push([verb(on.filter((r) => r.label === l && r.role !== "designer").map((r) => who(r.role)), "reviews ", "review "), ...tickets(l)]);
    const designer = on.find((r) => r.role === "designer");
    if (designer) clauses.push(designer.label ? ["the Designer reviews the built screens of ", ...tickets(designer.label)] : ["the Designer reviews the built screens"]);
    if (!clauses.length) return ["No agent on this team does this check."];
    // Each clause starts with words: the first gets the capital, or "Then" after another check step.
    const [[head, ...tail], ...rest] = clauses;
    const parts: PlainPart[] = [k > 0 ? `Then ${head}` : upper(head as string), ...tail, ...rest.flatMap((c, i) => [i === rest.length - 1 ? ", and " : ", ", ...c])];
    // Who looks at the screens, said once, on the first check step.
    const screens = k > 0 || designerChecks ? "" : mockups && checks.some((c) => c.roles.some((r) => r.role === "qa" && has("qa"))) ? ` ${upper(who("qa"))} checks the screens against the approved mockups.` : " Nobody reviews the screens.";
    return [...parts, "." + screens + fail];
  };

  // What each role does with the finished spec. The Code reviewer alone, on every spec, reads as it always has.
  const final = (s: FlowStep): PlainPart[] => {
    const on = s.roles.filter((r) => has(r.role));
    if (!on.length) return ["Nobody reads the whole change before it's ready to merge."];
    const back = checked ? "" : fail;
    if (on.length === 1 && on[0].role === "code_reviewer" && !on[0].label) return [`The Code reviewer reads the whole change once every ticket is done.${back}`];
    const does: Record<string, string> = { qa: "tries the whole spec", security: "reads the whole diff", designer: "goes through its screens", code_reviewer: "reads the whole change" };
    const parts = on.flatMap((r, i): PlainPart[] => [
      `${i === 0 ? "" : i === on.length - 1 ? " and " : ", "}${who(r.role)} ${does[r.role]}`,
      ...(r.label ? [" if it has ", ...tickets(r.label)] : []),
    ]);
    return ["Once every ticket is done, ", ...parts, `${on.length > 1 ? ", all at once" : ""}.${back}`];
  };

  const out: Omit<PlainStep, "n">[] = [];
  const label = design.roles[0]?.label;
  out.push({
    kind: "design", name: stepName(design), on: design.on, skipped: design.on ? skippedOf(design) : [],
    text: mockups ? ["The Designer draws the mockups for ", ...(label ? tickets(label) : ["every ticket"]), ". You approve them before the Dev builds."] : ["No mockups: the Dev builds from the ticket."],
  });
  const build = steps.find((s) => s.kind === "build");
  if (build) {
    const then = checked ? "The Dev builds the ticket and opens it for review." : review && reads ? `The Dev builds the ticket. Nothing checks it before the ${stepName(review) === NAME.final_review ? NAME.final_review : "final review"}.` : "The Dev builds the ticket. Nothing checks it before it's ready to merge.";
    out.push({ kind: "build", name: stepName(build), on: true, skipped: skippedOf(build), text: [then] });
  }
  checks.forEach((s, k) => out.push({ kind: "check", name: stepName(s), on: true, skipped: skippedOf(s), text: check(s, k) }));
  out.push(
    review
      ? { kind: "final_review", name: stepName(review), on: true, skipped: skippedOf(review), text: final(review) }
      : { kind: "final_review", name: NAME.final_review, on: false, skipped: [], text: ["Nobody reads the whole change before it's ready to merge."] },
  );
  let n = 0;
  return out.map((s) => ({ ...s, n: s.on ? ++n : 0 }));
}

/** Where the Designer works in a flow, one line per job it has: before the build (the Design step on), after it (in a
 *  check step) and at the end (in the final review). */
export function designerJobs(steps: FlowStep[]): { kind: StepKind; text: string; does: string }[] {
  const of = (label?: string) => (label === "ui" ? " of UI tickets" : label ? ` of tickets labelled ${label}` : "");
  const design = steps.find((s) => s.kind === "design" && s.on)?.roles.find((r) => r.role === "designer");
  const check = steps.filter((s) => s.kind === "check").flatMap((s) => s.roles).find((r) => r.role === "designer");
  const final = steps.find((s) => s.kind === "final_review")?.roles.find((r) => r.role === "designer");
  return [
    ...(design ? [{ kind: "design" as const, text: "Before the build:", does: `draws the mockups for ${design.label === "ui" ? "UI tickets" : design.label ? `tickets labelled ${design.label}` : "every ticket"}.` }] : []),
    ...(check ? [{ kind: "check" as const, text: "After the build:", does: `reviews the built screens${of(check.label)}.` }] : []),
    ...(final ? [{ kind: "final_review" as const, text: "At the end:", does: `goes through the whole spec's screens${final.label ? `, if it has ${final.label === "ui" ? "UI tickets" : `tickets labelled ${final.label}`}` : ""}.` }] : []),
  ];
}

/** Where design happens in a flow, in one line: a template card's "Design" line. */
export function designWords(steps: FlowStep[]): string {
  const mockups = steps.some((s) => s.kind === "design" && s.on);
  const checks = steps.some((s) => s.kind === "check" && s.roles.some((r) => r.role === "designer"));
  if (mockups) return checks ? "Mockups first, then the Designer reviews the built screens." : "Mockups first, then QA checks the screens against them.";
  return checks ? "The Designer reviews the built screens." : "No mockups, and nobody reviews the screens.";
}

// ---- Starting a flow (#1033): a template, or a description the Lead drafts from. ----

/** A ready-made flow the start screen offers. `badge`: the chip beside its name. */
export type Template = { name: string; does: string; badge?: string; steps: FlowStep[] };
const design = (on: boolean): FlowStep => ({ ...DESIGN, on });
const BUILD: FlowStep = { kind: "build", roles: [{ role: "dev" }], on: true };
const CHECKS: FlowStep = { kind: "check", roles: [{ role: "qa" }, { role: "security" }, { role: "designer", label: "ui" }], on: true };
const REVIEW: FlowStep = { kind: "final_review", roles: [{ role: "code_reviewer" }], on: true };

export const TEMPLATES: Template[] = [
  { name: "Quick", does: "The Dev builds, one reviewer looks.", steps: [design(false), BUILD, REVIEW] },
  { name: "Careful", does: "Three checks at once, then a final look.", badge: "Most teams", steps: [design(false), BUILD, CHECKS, REVIEW] },
  { name: "Full team", does: "Design first, then everyone checks.", steps: [design(true), BUILD, CHECKS, REVIEW] },
];

/** The template `steps` is, if it is one. */
export const templateOf = (steps: FlowStep[]) => TEMPLATES.find((t) => same(t.steps, steps)) ?? null;
