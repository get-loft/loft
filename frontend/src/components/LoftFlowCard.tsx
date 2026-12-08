import { Fragment, useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { Link } from "react-router";
import { Check, Plus, X } from "lucide-react";
import { api } from "../lib/api";
import { errorText } from "../lib/useAction";
import { cx } from "../lib/format";
import { fmtDateTime, relTime } from "../lib/time";
import {
  addCheckStep, addFinalReview, addRole, changeLine, checkRange, describeChange, graphRows, labelWords, missingRoles, moveStep, proposalRows, removeRole,
  removeStep, setDesign, setLabel, stepName,
  type FlowRole, type FlowStep, type GraphNode, type GraphRow, type LoftFlowView, type Mark,
} from "../lib/loftflow";
import type { NeedsYouItem } from "../lib/needsYou";
import { SettingsCard } from "./SettingsCard";
import { Sticker } from "./Sticker";
import { Dialog } from "./Dialog";
import { ElasticPill } from "./ElasticPill";
import { clearToast, toast } from "./FloatingBar";
import { menuShift } from "../lib/tipPosition";

/** How many change lines show before Show all. */
const SHOWN_CHANGES = 5;
const MARK: Record<Mark, [string, string]> = { new: ["New", "border-good/40 text-good"], changed: ["Changed", "border-warn/40 text-warn"], removed: ["Removed", "border-bad/40 text-bad"] };
const ABOUT: Record<FlowStep["kind"], string> = {
  design: "Mocks UI tickets before the build. Only UI tickets wait for it.",
  build: "Builds every ticket, and gets it back when a check fails.",
  check: "Checks every ticket it runs on. Roles in one step run together.",
  final_review: "Reviews the spec PR once every ticket has passed.",
};

type Picked = { step: number; role: string };
const sentence = (s: string) => s[0].toUpperCase() + s.slice(1);

/** The project's LoftFlow in Project settings, drawn as its agent graph: one node per role, top to bottom, checks that
 *  run together in a frame, a label condition in words on its edge and the red loop from a failed check back to the
 *  Dev. Tapping a node opens its panel (a sheet on a phone), tapping an edge's words changes them. Every edit saves at
 *  once and offers Undo; a save that fails puts the flow back and says why under the graph. A Lead's proposal waiting
 *  in Needs you shows on the graph with its New, Changed and Removed marks. */
export function LoftFlowCard({ project }: { project: string }) {
  const [view, setView] = useState<LoftFlowView | null>(null);
  const [loadErr, setLoadErr] = useState<string | null>(null);
  const [steps, setSteps] = useState<FlowStep[]>([]);
  const [fail, setFail] = useState<string | null>(null);
  const [picked, setPicked] = useState<Picked | null>(null);
  const [proposal, setProposal] = useState<NeedsYouItem | null>(null);
  const [showing, setShowing] = useState<"now" | "proposed">("proposed");
  const shown = useRef<FlowStep[]>([]);
  shown.current = steps;
  const saving = useRef(false);

  const load = useCallback(() => {
    setView(null);
    setLoadErr(null);
    api.loftflow(project).then((v) => (setView(v), setSteps(v.flow.steps))).catch((e) => setLoadErr(errorText(e)));
    // A Lead's proposal for this project, if one waits: without it the graph is the flow now.
    api.needsYouList().then((l) => setProposal(l.items.find((i) => i.loftflow?.project === project) ?? null)).catch(() => {});
  }, [project]);
  useEffect(load, [load]);

  // An edit made while a save runs: it shows at once and saves right after (the latest one holds every edit before it).
  type Edit = { next: FlowStep[]; undo: string; prev: FlowStep[] };
  const waiting = useRef<Edit | null>(null);

  const send = useCallback(
    (e: Edit) => {
      saving.current = true;
      api
        .setLoftflow(project, e.next)
        .then((v) => {
          setView(v);
          // A later edit is still to save: keep showing it.
          if (waiting.current) return;
          setSteps(v.flow.steps);
          toast(e.undo, { label: "Undo", run: () => saveRef.current(e.prev) });
        })
        .catch((err) => {
          // Put back what was saved last: the edits waiting on this one go too.
          setSteps(e.prev);
          setFail(errorText(err));
          waiting.current = null;
        })
        .finally(() => {
          saving.current = false;
          const w = waiting.current;
          waiting.current = null;
          if (w) send(w);
        });
    },
    [project],
  );

  const roles = view?.roles ?? [];
  const role = (r: string): FlowRole => roles.find((x) => x.role === r) ?? { role: r, label: r, agent: null };
  const name = (r: string) => role(r).label;

  /** Shows `next` and saves it, after the save running if there is one; a failure or Undo puts back `prev`. */
  const save = (next: FlowStep[], prev = shown.current) => {
    if (JSON.stringify(next) === JSON.stringify(prev)) return;
    // An Undo still showing would put back the flow from before this edit too, so it goes.
    clearToast();
    setSteps(next);
    shown.current = next;
    setFail(null);
    const e = { next, undo: sentence(describeChange(prev, next, name)), prev };
    if (saving.current) waiting.current = e;
    else send(e);
  };
  const saveRef = useRef(save);
  saveRef.current = save;

  const p = proposal?.loftflow;
  const onProposal = !!p && showing === "proposed";

  return (
    <SettingsCard title="LoftFlow" description="How every Delivery checks this project's tickets: who does what, in order, top to bottom. Tap an agent to change its step.">
      {loadErr ? (
        <div className="flex flex-wrap items-center gap-3">
          <p role="alert" className="min-w-0 flex-1 text-[13.5px] text-bad [overflow-wrap:anywhere]">Couldn't load the LoftFlow: {loadErr}.</p>
          <button type="button" className="btn" onClick={load}>Try again</button>
        </div>
      ) : !view ? (
        <div aria-busy="true" aria-label="Loading the LoftFlow" className="flex flex-col items-center">
          {[0, 1, 2].map((i) => (
            <Fragment key={i}>
              {i > 0 && <Edge />}
              <div className={cx("skeleton h-[54px] rounded-xl", i === 2 ? "w-full max-w-md" : "w-44")} />
            </Fragment>
          ))}
        </div>
      ) : (
        <>
          {p && proposal && (
            <div className="flex flex-wrap items-center gap-x-3 gap-y-2 rounded-xl border border-warn/30 px-3.5 py-2.5" data-loftflow-proposal>
              {p.lead_avatar && <Sticker avatar={p.lead_avatar} lead size={24} />}
              <span className="min-w-0 flex-1 text-[13px] text-fg [overflow-wrap:anywhere]">
                {proposal.agent?.name ?? "The Lead"} proposes a change: {proposal.title}
              </span>
              <div role="group" aria-label="Show" className="relative inline-flex items-center rounded-full border border-line bg-ink-900 p-0.5">
                <ElasticPill className="inset-y-0.5 bg-white/10" />
                {(["now", "proposed"] as const).map((v) => (
                  <button key={v} type="button" data-tab aria-pressed={showing === v} onClick={() => setShowing(v)} className={cx("relative rounded-full px-3 py-1 text-[13px] transition-colors", showing === v ? "text-fg" : "text-fg-3 hover:text-fg")}>
                    {v === "now" ? "Now" : "Proposed"}
                  </button>
                ))}
              </div>
              <Link to={`/needs-you?item=${encodeURIComponent(proposal.id)}`} className="btn-ghost -mr-2 text-[12.5px]">Review in Needs you</Link>
            </div>
          )}
          <Graph
            rows={onProposal ? proposalRows(p.now.steps, p.proposed.steps) : graphRows(steps)}
            role={role}
            project={project}
            picked={onProposal ? null : picked}
            onPick={onProposal ? undefined : setPicked}
            onLabel={(n, l) => save(setLabel(steps, n.step, n.role, l))}
          />
          {!onProposal && (
            <div className="flex flex-wrap items-center justify-center gap-1">
              <RoleMenuButton roles={missingRoles(null).map(role)} onPick={(r) => save(addCheckStep(steps, r))} label={<><Plus className="size-3.5" /> Add a check step</>} className="btn-ghost" />
              {!steps.some((s) => s.kind === "final_review") && (
                <button type="button" className="btn-ghost" onClick={() => save(addFinalReview(steps))}>
                  <Plus className="size-3.5" /> Add Code Review
                </button>
              )}
            </div>
          )}
          {fail && <p role="alert" className="text-[12.5px] text-bad [overflow-wrap:anywhere]">Couldn't save: {fail}. Your change was undone.</p>}
          <Changes view={view} name={name} />
          {picked && !onProposal && steps[picked.step]?.roles.some((r) => r.role === picked.role) && (
            <NodePanel steps={steps} picked={picked} role={role} project={project} save={save} onMove={(step) => setPicked({ ...picked, step })} onClose={() => setPicked(null)} />
          )}
        </>
      )}
    </SettingsCard>
  );
}

/** The arrow between two rows. */
function Edge({ children }: { children?: ReactNode }) {
  return (
    <div className="relative flex h-9 w-full justify-center">
      <span aria-hidden className="absolute inset-y-0 left-1/2 w-[1.5px] -translate-x-1/2 bg-line-strong" />
      <svg aria-hidden viewBox="0 0 10 6" className="absolute bottom-0 left-1/2 h-1.5 w-2.5 -translate-x-1/2 fill-fg-3"><path d="M0 0h10L5 6z" /></svg>
      {children && <span className="relative self-center">{children}</span>}
    </div>
  );
}

/** The graph: each step a row, top to bottom, joined by arrows; a check step with several roles is a frame, "Check ·
 *  all at once"; the fail loop runs on the right, from the last check back up to the Dev. Read-only without `onPick`. */
function Graph({ rows, role, project, picked, onPick, onLabel }: {
  rows: GraphRow[];
  role: (r: string) => FlowRole;
  project: string;
  picked: Picked | null;
  onPick?: (p: Picked) => void;
  onLabel: (n: GraphNode, label: string | null) => void;
}) {
  const box = useRef<HTMLDivElement>(null);
  const [loop, setLoop] = useState<string | null>(null);
  const last = rows.map((r) => r.kind).lastIndexOf("check");
  const shape = rows.map((r) => `${r.kind}:${r.nodes.length}`).join(" ");
  // The loop is measured from the rows: out of the last check row's right edge, up the gutter on the right, into the
  // Dev's right edge.
  useLayoutEffect(() => {
    const el = box.current;
    if (!el || last < 0) return setLoop(null);
    const draw = () => {
      const o = el.getBoundingClientRect();
      const dev = el.querySelector("[data-kind='build'] [data-node]")?.getBoundingClientRect();
      const check = el.querySelectorAll("ol > li")[last]?.querySelector("[data-row]")?.getBoundingClientRect();
      if (!dev || !check) return setLoop(null);
      const x = o.width - 12;
      const y = (r: DOMRect) => Math.round(r.top + r.height / 2 - o.top);
      setLoop(`M${Math.round(check.right - o.left)} ${y(check)} H${x} V${y(dev)} H${Math.round(dev.right - o.left) + 2}`);
    };
    draw();
    if (typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(draw);
    ro.observe(el);
    return () => ro.disconnect();
  }, [shape, last]);

  // Labels a node's edge can take, read from the repo when an edge's menu first opens.
  const [labels, setLabels] = useState<{ list: string[] } | { err: string } | null>(null);
  const loadLabels = () => labels === null && api.projectLabels(project).then((v) => setLabels({ list: v.labels })).catch((e) => setLabels({ err: errorText(e) }));

  const words = (n: GraphNode, kind: GraphRow["kind"]) => {
    if (!n.label) return null;
    // The Design step's label is fixed (ui); a check role's edge is tappable.
    if (kind !== "check" || !onPick || n.step < 0) return <span className="chip bg-ink-850 py-0 text-[11px] text-fg-2">{labelWords(n.label)}</span>;
    return <LabelMenu role={role(n.role)} label={n.label} labels={labels} onOpen={loadLabels} onPick={(l) => onLabel(n, l)} />;
  };

  return (
    <div className="space-y-2">
      <div ref={box} className="relative mx-auto max-w-2xl">
      <ol aria-label="LoftFlow" className="flex flex-col items-center pr-8">
        {rows.map((row, i) => {
          const frame = row.kind === "check" && row.nodes.length > 1;
          const node = (n: GraphNode) => (
            <Node key={n.role} node={n} role={role(n.role)} kind={row.kind} off={!row.on} picked={!!picked && picked.step === n.step && picked.role === n.role} onPick={onPick && n.step >= 0 ? () => onPick({ step: n.step, role: n.role }) : undefined} />
          );
          return (
            <li key={`${row.step}:${i}`} data-kind={row.kind} className="flex w-full flex-col items-center">
              {i > 0 && <Edge>{!frame && row.nodes[0] && words(row.nodes[0], row.kind)}</Edge>}
              {frame ? (
                <div data-row className="w-full rounded-2xl border border-dashed border-line-strong px-3 pb-3 pt-2">
                  <div className="eyebrow pb-2 text-center">{stepName({ kind: row.kind, roles: [], on: true })} · all at once</div>
                  <div className="flex flex-wrap items-end justify-center gap-x-3 gap-y-3">
                    {row.nodes.map((n) => (
                      <div key={n.role} className="flex flex-col items-center gap-1.5">
                        {words(n, row.kind)}
                        {node(n)}
                      </div>
                    ))}
                  </div>
                </div>
              ) : (
                <div data-row className="flex flex-col items-center">{row.nodes.map(node)}</div>
              )}
            </li>
          );
        })}
      </ol>
      {loop && (
        <svg aria-hidden focusable="false" className="pointer-events-none absolute inset-0 size-full overflow-visible">
          <defs>
            <marker id="loftflow-fail" viewBox="0 0 6 10" refX="5" refY="5" markerWidth="6" markerHeight="10" orient="auto-start-reverse" markerUnits="userSpaceOnUse">
              <path d="M0 0L6 5L0 10z" className="fill-bad" />
            </marker>
          </defs>
          <path d={loop} fill="none" strokeWidth={1.5} strokeLinejoin="round" className="stroke-bad" markerEnd="url(#loftflow-fail)" data-loop />
        </svg>
      )}
      </div>
      {last >= 0 && (
        <p className="flex items-center justify-center gap-2 text-center text-[12px] text-fg-3">
          <span aria-hidden className="h-[1.5px] w-5 shrink-0 bg-bad" />
          A failed check goes back to the Dev, then every check runs again.
        </p>
      )}
    </div>
  );
}

/** One agent: its sticker, its role and who's in it, a proposal's mark. A button opening its panel when editable. */
function Node({ node, role, kind, off, picked, onPick }: { node: GraphNode; role: FlowRole; kind: GraphRow["kind"]; off: boolean; picked: boolean; onPick?: () => void }) {
  const mark = node.mark && MARK[node.mark];
  const body = (
    <>
      {role.agent ? <Sticker avatar={role.agent.avatar} size={28} /> : <span className="size-7 shrink-0 rounded-full border border-dashed border-fg-3/60" />}
      <span className={cx("min-w-0 flex-1", node.mark === "removed" && "line-through decoration-fg-3")}>
        <span className="block truncate text-[13.5px] text-fg">{role.label}</span>
        <span className="block truncate text-[11.5px] text-fg-3">{off ? `${stepName({ kind, roles: [], on: false })} · off` : (role.agent?.name ?? "No one: skipped")}</span>
      </span>
      {mark && <span className={cx("chip shrink-0 py-0 text-[10.5px]", mark[1])}>{mark[0]}</span>}
    </>
  );
  const look = cx(
    "flex w-48 max-w-full items-center gap-2.5 rounded-xl border bg-ink-850 px-3 py-2.5 text-left",
    off ? "border-dashed border-fg-3/60" : picked ? "border-fg-3" : "border-line-strong",
    (off || node.mark === "removed") && "opacity-60",
  );
  if (!onPick) return <div data-node className={look}>{body}</div>;
  return (
    <button type="button" data-node aria-haspopup="dialog" aria-expanded={picked} aria-label={`${role.label}, ${off ? "off" : (role.agent?.name ?? "no one on the team")}: open its step`} onClick={onPick} className={cx(look, "transition-colors hover:bg-ink-800")}>
      {body}
    </button>
  );
}

/** A node's panel: what its step does and its edits. A side panel from sm, a bottom sheet on a phone. */
function NodePanel({ steps, picked, role, project, save, onMove, onClose }: {
  steps: FlowStep[];
  picked: Picked;
  role: (r: string) => FlowRole;
  project: string;
  save: (next: FlowStep[]) => void;
  onMove: (step: number) => void;
  onClose: () => void;
}) {
  const i = picked.step;
  const s = steps[i];
  const r = role(picked.role);
  const here = s.roles.find((x) => x.role === picked.role);
  const [first, end] = checkRange(steps);
  const [labels, setLabels] = useState<{ list: string[] } | { err: string } | null>(null);
  const loadLabels = () => labels === null && api.projectLabels(project).then((v) => setLabels({ list: v.labels })).catch((e) => setLabels({ err: errorText(e) }));
  const move = (to: number) => (save(moveStep(steps, i, to)), onMove(to));
  return (
    <Dialog title={`${r.label}: ${stepName(s)}`} size="panel" onClose={onClose} className="space-y-5 p-5">
      <div className="flex items-start gap-3">
        {r.agent ? <Sticker avatar={r.agent.avatar} size={40} /> : <span className="size-10 shrink-0 rounded-full border border-dashed border-fg-3/60" />}
        <div className="min-w-0 flex-1">
          <div className="eyebrow">{stepName(s)} · step {i + 1} of {steps.length}</div>
          <h2 className="truncate text-[16px] font-medium tracking-[-0.01em]">{r.label}</h2>
          <p className="truncate text-[12.5px] text-fg-3">{r.agent ? r.agent.name : "No one on the team: the step skips it"}</p>
        </div>
        <button type="button" autoFocus className="btn-ghost -mr-2 -mt-1" onClick={onClose} aria-label="Close"><X className="size-4" /></button>
      </div>
      <p className="text-[13.5px] text-fg-2">{ABOUT[s.kind]}</p>

      {s.kind === "design" && (
        <div className="flex items-center justify-between gap-3">
          <span className="text-[13.5px] text-fg">Design step</span>
          <button type="button" role="switch" aria-checked={s.on} aria-label="Design step, before the build" onClick={() => save(setDesign(steps, !s.on))} className={cx("flex h-5 w-9 shrink-0 items-center rounded-full p-0.5 transition-colors", s.on ? "bg-accent" : "bg-ink-700")}>
            <span className={cx("size-4 rounded-full bg-ink-950 transition-transform", s.on && "translate-x-4")} />
          </button>
        </div>
      )}

      {s.kind === "check" && (
        <>
          <div className="space-y-1.5">
            <div className="eyebrow">Runs on</div>
            <LabelMenu role={r} label={here?.label} labels={labels} onOpen={loadLabels} onPick={(l) => save(setLabel(steps, i, picked.role, l))} wide />
          </div>
          <div className="space-y-1.5">
            <div className="eyebrow">In this step, all at once</div>
            <div className="flex flex-wrap items-center gap-2">
              {s.roles.map((x) => (
                <RoleChip key={x.role} role={role(x.role)} label={x.label} onRemove={() => (save(removeRole(steps, i, x.role)), x.role === picked.role && onClose())} />
              ))}
              <RoleMenuButton roles={missingRoles(s).map(role)} onPick={(x) => save(addRole(steps, i, x))} label="+ Role" className="rounded-full border border-dashed border-line-strong px-2.5 py-0.5 text-[12.5px] text-fg-2 hover:border-white/25 hover:text-fg" />
            </div>
          </div>
          <div className="flex flex-wrap gap-2">
            <button type="button" className="btn" disabled={i <= first} onClick={() => move(i - 1)}>Move up</button>
            <button type="button" className="btn" disabled={i >= end} onClick={() => move(i + 1)}>Move down</button>
          </div>
        </>
      )}

      {(s.kind === "check" || s.kind === "final_review") && (
        <button type="button" className="btn text-bad" onClick={() => (save(removeStep(steps, i)), onClose())}>
          Remove the {stepName(s)} step
        </button>
      )}
    </Dialog>
  );
}

/** Which tickets a role runs on: "Every ticket" or a label in words; it opens the repo's labels to pick from. */
function LabelMenu({ role, label, labels, onOpen, onPick, wide }: {
  role: FlowRole;
  label?: string;
  labels: { list: string[] } | { err: string } | null;
  onOpen: () => void;
  onPick: (l: string | null) => void;
  wide?: boolean;
}) {
  const [open, setOpen] = useState(false);
  return (
    <Popover open={open} onClose={() => setOpen(false)} menu={
      <div role="menu" aria-label={`Only on tickets labelled… (${role.label})`} className="py-1">
        <div className="px-3 pb-1 pt-1.5 text-[11.5px] text-fg-3">Only on tickets labelled…</div>
        <MenuRow onPick={() => (setOpen(false), onPick(null))} on={!label}>Every ticket</MenuRow>
        {labels === null && <div className="mx-3 my-1.5 h-5 skeleton rounded-lg" />}
        {labels && "err" in labels && <p className="px-3 py-1.5 text-[12px] text-bad [overflow-wrap:anywhere]">Couldn't read the repo's labels: {labels.err}</p>}
        {labels && "list" in labels && (
          <div className="max-h-60 overflow-y-auto">
            {labels.list.map((l) => (
              <MenuRow key={l} onPick={() => (setOpen(false), onPick(l))} on={l === label}>
                <span className="font-mono text-[12px]">{l}</span>
              </MenuRow>
            ))}
          </div>
        )}
      </div>
    }>
      <button
        type="button"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label={`${role.label} runs on: ${label ? labelWords(label) : "every ticket"}. Change`}
        onClick={() => (setOpen(!open), onOpen())}
        className={cx(wide ? "btn" : "chip bg-ink-850 py-0 text-[11px] text-fg-2 hover:border-white/25 hover:text-fg")}
      >
        {label ? labelWords(label) : "Every ticket"}
      </button>
    </Popover>
  );
}

/** A role, read-only: its agent's sticker, its name, its label and, with `onRemove`, × to remove it. */
export function RoleChip({ role, label, onRemove }: { role: FlowRole; label?: string; onRemove?: () => void }) {
  return (
    <span className={cx("inline-flex max-w-full min-w-0 items-center gap-1.5 whitespace-nowrap rounded-full border border-line-strong bg-ink-850 py-0.5 pl-1 text-[13px]", onRemove ? "pr-1" : "pr-3")} title={role.agent?.name}>
      {role.agent ? <Sticker avatar={role.agent.avatar} size={20} /> : <span className="size-5 shrink-0 rounded-full border border-dashed border-fg-3/60" />}
      <span className="shrink-0 text-[13px] text-fg">{role.label}</span>
      {label && <span className="chip block min-w-0 truncate py-0 text-[10.5px]" title={label}>{label}</span>}
      {onRemove && (
        <button type="button" aria-label={`Remove ${role.label}`} onClick={onRemove} className="hit-44 rounded-full p-1 text-fg-3 hover:text-fg">
          <X className="size-3" />
        </button>
      )}
    </span>
  );
}

/** A button that opens the menu of roles to add: each with its agent, or dimmed when the team has no one in it. */
function RoleMenuButton({ roles, onPick, label, className }: { roles: FlowRole[]; onPick: (role: string) => void; label: ReactNode; className: string }) {
  const [open, setOpen] = useState(false);
  if (roles.length === 0) return null;
  return (
    <Popover open={open} onClose={() => setOpen(false)} menu={
      <div role="menu" aria-label="Add a role" className="p-1">
        {roles.map((r) => (
          <button key={r.role} type="button" role="menuitem" onClick={() => (setOpen(false), onPick(r.role))} className="flex w-full items-center gap-3 rounded-lg px-2.5 py-2 text-left hover:bg-white/5 focus-visible:bg-white/5 focus-visible:outline-none">
            {r.agent ? <Sticker avatar={r.agent.avatar} size={28} /> : <span className="size-7 shrink-0 rounded-full border border-dashed border-fg-3/60" />}
            <span className={cx("min-w-0", !r.agent && "opacity-60")}>
              <span className="block text-[13.5px] text-fg">{r.label}</span>
              <span className="block text-[11.5px] text-fg-3">{r.agent ? r.agent.name : "No one on the team: the step skips it"}</span>
            </span>
          </button>
        ))}
      </div>
    }>
      <button type="button" aria-haspopup="menu" aria-expanded={open} onClick={() => setOpen(!open)} className={className}>
        {label}
      </button>
    </Popover>
  );
}

function MenuRow({ on, onPick, children }: { on: boolean; onPick: () => void; children: ReactNode }) {
  return (
    <button type="button" role="menuitemradio" aria-checked={on} onClick={onPick} className="flex w-full items-center gap-2 px-3 py-1.5 text-left text-[13px] text-fg hover:bg-white/5 focus-visible:bg-white/5 focus-visible:outline-none">
      <span className="min-w-0 flex-1 [overflow-wrap:anywhere]">{children}</span>
      {on && <Check className="size-3.5 text-accent" />}
    </button>
  );
}

/** A menu under its button, closed by a click outside or Escape. */
function Popover({ open, onClose, menu, children }: { open: boolean; onClose: () => void; menu: ReactNode; children: ReactNode }) {
  const box = useRef<HTMLSpanElement>(null);
  const pop = useRef<HTMLDivElement>(null);
  // Opened near a phone's right edge, the menu moves left to stay on screen.
  const [shift, setShift] = useState(0);
  useLayoutEffect(() => {
    if (!open || !pop.current || !box.current) return setShift(0);
    setShift(menuShift(box.current.getBoundingClientRect().left, pop.current.offsetWidth, document.documentElement.clientWidth));
  }, [open]);
  useEffect(() => {
    if (!open) return;
    const close = (e: MouseEvent) => !box.current?.contains(e.target as Node) && onClose();
    const esc = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    document.addEventListener("mousedown", close);
    document.addEventListener("keydown", esc);
    return () => {
      document.removeEventListener("mousedown", close);
      document.removeEventListener("keydown", esc);
    };
  }, [open, onClose]);
  return (
    <span ref={box} className="relative inline-flex">
      {children}
      {open && (
        <div ref={pop} style={{ left: shift }} className="absolute top-full z-30 mt-1.5 w-72 max-w-[calc(100vw-2rem)] rounded-xl border border-line-strong bg-ink-800 shadow-xl">
          {menu}
        </div>
      )}
    </span>
  );
}

/** The change log: who changed the LoftFlow and when, newest first, the last 5 with Show all for the rest. */
function Changes({ view, name }: { view: LoftFlowView; name: (r: string) => string }) {
  const [all, setAll] = useState(false);
  const lines = [...view.log.map((e) => ({ text: changeLine(e, name), at: e.at as string | null })), { text: "Made from the Ticket reviewers setting", at: null }];
  const shown = all ? lines : lines.slice(0, SHOWN_CHANGES);
  return (
    <div className="space-y-1">
      <div className="eyebrow pb-1">Changes</div>
      <ul className="divide-y divide-line border-t border-line">
        {shown.map((l, i) => (
          <li key={i} className="flex items-baseline gap-3 py-2 text-[13px] text-fg-2">
            <span className="min-w-0 flex-1 [overflow-wrap:anywhere]">{l.text}</span>
            {l.at && <span className="shrink-0 font-mono text-[11px] text-fg-3" title={fmtDateTime(l.at)}>{relTime(l.at)}</span>}
          </li>
        ))}
      </ul>
      {!all && lines.length > SHOWN_CHANGES && (
        <button type="button" className="btn-ghost -ml-2.5" onClick={() => setAll(true)}>Show all</button>
      )}
    </div>
  );
}
