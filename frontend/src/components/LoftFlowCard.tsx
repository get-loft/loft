import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { Check, GripVertical, Plus, X } from "lucide-react";
import { api } from "../lib/api";
import { errorText } from "../lib/useAction";
import { cx } from "../lib/format";
import { fmtDateTime, relTime } from "../lib/time";
import {
  addCheckStep, addFinalReview, addRole, changeLine, missingRoles, moveStep, removeRole, removeStep, setDesign, setLabel, stepName, checkRange,
  type FlowRole, type FlowStep, type LoftFlowView,
} from "../lib/loftflow";
import { SettingsCard } from "./SettingsCard";
import { Sticker } from "./Sticker";
import { clearToast, toast } from "./FloatingBar";
import { menuShift } from "../lib/tipPosition";

/** How many change lines show before Show all. */
const SHOWN_CHANGES = 5;
const HINT: Partial<Record<FlowStep["kind"], string>> = { design: "before the build", final_review: "on the spec PR" };

/** The project's LoftFlow in Project settings: its steps on a rail, edited in place. Every edit saves at once; a
 *  removal can be undone from its toast, and a save that fails puts the flow back and says why under that step. */
export function LoftFlowCard({ project }: { project: string }) {
  const [view, setView] = useState<LoftFlowView | null>(null);
  const [loadErr, setLoadErr] = useState<string | null>(null);
  const [steps, setSteps] = useState<FlowStep[]>([]);
  // A failed save: under the step it was about (null: under the rail).
  const [fail, setFail] = useState<{ at: number | null; why: string } | null>(null);
  const [said, setSaid] = useState("");
  const shown = useRef<FlowStep[]>([]);
  shown.current = steps;
  const saving = useRef(false);

  const load = useCallback(() => {
    setView(null);
    setLoadErr(null);
    api.loftflow(project).then((v) => (setView(v), setSteps(v.flow.steps))).catch((e) => setLoadErr(errorText(e)));
  }, [project]);
  useEffect(load, [load]);

  // An edit made while a save runs: it shows at once and saves right after (the latest one holds every edit before it).
  type Edit = { next: FlowStep[]; at: number | null; undo?: string; prev: FlowStep[] };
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
          if (e.undo) toast(e.undo, { label: "Undo", run: () => saveRef.current(e.prev, null) });
        })
        .catch((err) => {
          // Put back what was saved last: the edits waiting on this one go too.
          setSteps(e.prev);
          setFail({ at: e.at, why: errorText(err) });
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

  /** Shows `next` and saves it, after the save running if there is one; `prev` is what a failure or Undo puts back
   *  (what's shown, unless a drag changed it). */
  const save = useCallback(
    (next: FlowStep[], at: number | null, undo?: string, prev = shown.current): boolean => {
      // An Undo still showing would put back the flow from before this edit too, so it goes.
      clearToast();
      setSteps(next);
      shown.current = next;
      setFail(null);
      if (saving.current) waiting.current = { next, at, undo, prev };
      else send({ next, at, undo, prev });
      return true;
    },
    [send],
  );
  const saveRef = useRef(save);
  saveRef.current = save;

  const roles = view?.roles ?? [];
  const role = (r: string): FlowRole => roles.find((x) => x.role === r) ?? { role: r, label: r, agent: null };
  const name = (r: string) => role(r).label;

  return (
    <SettingsCard title="LoftFlow" description="The steps every Delivery runs on this project's tickets, in order. Roles in one step run together.">
      {loadErr ? (
        <div className="flex flex-wrap items-center gap-3">
          <p role="alert" className="min-w-0 flex-1 text-[13.5px] text-bad [overflow-wrap:anywhere]">Couldn't load the LoftFlow: {loadErr}.</p>
          <button type="button" className="btn" onClick={load}>Try again</button>
        </div>
      ) : !view ? (
        <Rail aria-busy>
          {[0, 1, 2].map((i) => (
            <li key={i} className="flex items-center gap-3">
              <Dot>·</Dot>
              <div className="skeleton h-[60px] flex-1 rounded-xl" />
            </li>
          ))}
        </Rail>
      ) : (
        <>
          <Steps project={project} steps={steps} role={role} fail={fail} save={save} setSteps={setSteps} announce={setSaid} />
          <div className="flex flex-wrap items-center gap-1">
            <RoleMenuButton roles={roles} step={null} onPick={(r) => save(addCheckStep(steps, r), null)} label={<><Plus className="size-3.5" /> Add a check step</>} className="btn-ghost" />
            {!steps.some((s) => s.kind === "final_review") && (
              <button type="button" className="btn-ghost" onClick={() => save(addFinalReview(steps), null)}>
                <Plus className="size-3.5" /> Add Code Review
              </button>
            )}
          </div>
          {fail?.at === null && <FailLine why={fail.why} />}
          <Changes view={view} name={name} />
          <p aria-live="polite" className="sr-only">{said}</p>
        </>
      )}
    </SettingsCard>
  );
}

/** The rail: the steps' boxes joined by a line on the left. */
function Rail({ children, ...rest }: { children: ReactNode; "aria-busy"?: boolean; "aria-label"?: string }) {
  return (
    <ol className="relative space-y-3 before:absolute before:bottom-4 before:left-[9.25px] before:top-4 before:w-[1.5px] before:bg-line-strong before:content-['']" {...rest}>
      {children}
    </ol>
  );
}

function Dot({ off, children }: { off?: boolean; children: ReactNode }) {
  return (
    <span aria-hidden className={cx("relative flex size-5 shrink-0 items-center justify-center rounded-full border bg-ink-850 font-mono text-[10.5px] text-fg-2 tabular-nums", off ? "border-dashed border-fg-3/60" : "border-line-strong")}>
      {children}
    </span>
  );
}

function FailLine({ why }: { why: string }) {
  return <p role="alert" className="text-[12.5px] text-bad [overflow-wrap:anywhere]">Couldn't save: {why}. Your change was undone.</p>;
}

function Steps({ project, steps, role, fail, save, setSteps, announce }: {
  project: string;
  steps: FlowStep[];
  role: (r: string) => FlowRole;
  fail: { at: number | null; why: string } | null;
  save: (next: FlowStep[], at: number | null, undo?: string, prev?: FlowStep[]) => boolean;
  setSteps: (s: FlowStep[]) => void;
  announce: (s: string) => void;
}) {
  const boxes = useRef<(HTMLLIElement | null)[]>([]);
  const handles = useRef<(HTMLButtonElement | null)[]>([]);
  const [focusAt, setFocusAt] = useState<number | null>(null);
  // A drag in progress: the flow before it, and where the dragged step is now.
  const drag = useRef<{ before: FlowStep[]; at: number } | null>(null);
  const [dragging, setDragging] = useState<number | null>(null);
  const [labels, setLabels] = useState<{ list: string[] } | { err: string } | null>(null);
  const loadLabels = () => labels === null && api.projectLabels(project).then((v) => setLabels({ list: v.labels })).catch((e) => setLabels({ err: errorText(e) }));

  useEffect(() => {
    if (focusAt === null) return;
    handles.current[focusAt]?.focus();
    setFocusAt(null);
  }, [focusAt, steps]);

  const checks = steps.filter((s) => s.kind === "check").length;
  const where = (i: number) => `step ${i + 1} of ${steps.length}`;

  const onKey = (i: number) => (e: React.KeyboardEvent) => {
    if (e.key !== "ArrowUp" && e.key !== "ArrowDown") return;
    e.preventDefault();
    const next = moveStep(steps, i, i + (e.key === "ArrowUp" ? -1 : 1));
    if (next === steps || JSON.stringify(next) === JSON.stringify(steps)) return;
    const to = i + (e.key === "ArrowUp" ? -1 : 1);
    if (!save(next, to)) return;
    setFocusAt(to);
    announce(`Check moved to ${where(to)}.`);
  };

  // Dragging by the handle: the step follows the pointer among the check steps, and the new order saves on release.
  const onDown = (i: number) => (e: React.PointerEvent) => {
    if (e.button !== 0) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    drag.current = { before: steps, at: i };
    setDragging(i);
  };
  const onMove = (e: React.PointerEvent) => {
    const d = drag.current;
    if (!d) return;
    const [first, last] = checkRange(steps);
    let to = d.at;
    for (let j = first; j <= last; j++) {
      const r = boxes.current[j]?.getBoundingClientRect();
      if (!r) continue;
      if (j < d.at && e.clientY < r.top + r.height / 2) to = Math.min(to, j);
      if (j > d.at && e.clientY > r.top + r.height / 2) to = Math.max(to, j);
    }
    if (to === d.at) return;
    setSteps(moveStep(steps, d.at, to));
    d.at = to;
    setDragging(to);
  };
  const onUp = () => {
    const d = drag.current;
    if (!d) return;
    drag.current = null;
    setDragging(null);
    if (JSON.stringify(d.before) === JSON.stringify(steps)) return;
    if (!save(steps, d.at, undefined, d.before)) return setSteps(d.before);
    announce(`Check moved to ${where(d.at)}.`);
  };

  return (
    <Rail aria-label="Steps">
      {steps.map((s, i) => {
        const off = s.kind === "design" && !s.on;
        const removable = s.kind === "check" || s.kind === "final_review";
        return (
          <li key={i} ref={(el) => void (boxes.current[i] = el)} className="space-y-1.5">
            <div className="flex items-center gap-3">
              <Dot off={off}>{i + 1}</Dot>
              <div
                className={cx(
                  "flex min-w-0 flex-1 flex-wrap items-center gap-x-3 gap-y-2.5 rounded-xl border bg-ink-900 px-4 py-3 sm:flex-nowrap",
                  dragging === i ? "border-line-strong shadow-xl" : "border-line",
                )}
              >
                {s.kind === "check" && (
                  <button
                    type="button"
                    ref={(el) => void (handles.current[i] = el)}
                    aria-label={`Move the Check step, ${where(i)}. The arrow keys move it.`}
                    title="Drag, or use the arrow keys, to move it"
                    disabled={checks < 2}
                    onKeyDown={onKey(i)}
                    onPointerDown={onDown(i)}
                    onPointerMove={onMove}
                    onPointerUp={onUp}
                    onPointerCancel={onUp}
                    className="-ml-1.5 shrink-0 cursor-grab touch-none rounded p-0.5 text-fg-3 hover:text-fg disabled:cursor-default disabled:opacity-40 active:cursor-grabbing"
                  >
                    <GripVertical className="size-4" />
                  </button>
                )}
                <div className={cx("min-w-0 sm:w-32 sm:shrink-0", off && "opacity-50")}>
                  <div className="text-[13.5px] text-fg">{stepName(s)}</div>
                  {HINT[s.kind] && <div className="text-[11.5px] text-fg-3">{HINT[s.kind]}</div>}
                </div>
                <div className={cx("relative order-last flex basis-full flex-wrap items-center gap-2 sm:order-none sm:basis-auto sm:flex-1", off && "opacity-50")}>
                  {s.roles.map((r) => (
                    <RoleChip
                      key={r.role}
                      role={role(r.role)}
                      label={s.kind === "check" ? r.label : undefined}
                      labels={s.kind === "check" ? labels : undefined}
                      onOpen={loadLabels}
                      onLabel={(l) => save(setLabel(steps, i, r.role, l), i)}
                      onRemove={s.kind === "check" ? () => save(removeRole(steps, i, r.role), i, `Removed ${role(r.role).label} from Check`) : undefined}
                    />
                  ))}
                  {s.kind === "design" && <span className="chip py-0">only on {s.roles[0]?.label ?? "ui"}</span>}
                  {s.kind === "check" && <RoleMenuButton roles={missingRoles(s).map(role)} step={s} onPick={(r) => save(addRole(steps, i, r), i)} label="+ Role" className="rounded-full border border-dashed border-line-strong px-2.5 py-0.5 text-[12.5px] text-fg-2 hover:border-white/25 hover:text-fg" />}
                </div>
                <div className="ml-auto flex shrink-0 items-center">
                  {s.kind === "design" && (
                    <button
                      type="button"
                      role="switch"
                      aria-checked={s.on}
                      aria-label="Design step, before the build"
                      onClick={() => save(setDesign(steps, !s.on), i)}
                      className={cx("flex h-5 w-9 shrink-0 items-center rounded-full p-0.5 transition-colors", s.on ? "bg-accent" : "bg-ink-700")}
                    >
                      <span className={cx("size-4 rounded-full bg-ink-950 transition-transform", s.on && "translate-x-4")} />
                    </button>
                  )}
                  {removable && (
                    <button
                      type="button"
                      aria-label={`Remove the ${stepName(s)} step`}
                      title={`Remove the ${stepName(s)} step`}
                      onClick={() => save(removeStep(steps, i), i, `Removed the ${stepName(s)} step`)}
                      className="hit-44 rounded-full p-1 text-fg-3 hover:bg-white/5 hover:text-fg"
                    >
                      <X className="size-3.5" />
                    </button>
                  )}
                </div>
              </div>
            </div>
            {fail?.at === i && (
              <div className="pl-8">
                <FailLine why={fail.why} />
              </div>
            )}
          </li>
        );
      })}
    </Rail>
  );
}

/** A role in a step: its agent's sticker, its name, its label and, in a check step, × to remove it. Clicking a check
 *  step's role opens "Only on tickets labelled…". */
export function RoleChip({ role, label, labels, onOpen, onLabel, onRemove }: {
  role: FlowRole;
  label?: string;
  /** None: a read-only chip. */
  labels?: { list: string[] } | { err: string } | null;
  onOpen?: () => void;
  onLabel?: (l: string | null) => void;
  onRemove?: () => void;
}) {
  const [open, setOpen] = useState(false);
  const face = role.agent ? <Sticker avatar={role.agent.avatar} size={20} /> : <span className="size-5 shrink-0 rounded-full border border-dashed border-fg-3/60" />;
  const body = (
    <>
      {face}
      <span className="shrink-0 text-[13px] text-fg">{role.label}</span>
      {label && <span className="chip block min-w-0 truncate py-0 text-[10.5px]" title={label}>{label}</span>}
    </>
  );
  const pill = "inline-flex max-w-full min-w-0 items-center gap-1.5 whitespace-nowrap rounded-full border border-line-strong bg-ink-850 py-0.5 pl-1 text-[13px]";
  if (labels === undefined) return <span className={cx(pill, "pr-3")} title={role.agent?.name}>{body}</span>;
  return (
    <Popover open={open} onClose={() => setOpen(false)} menu={
      <div role="menu" aria-label={`Only on tickets labelled… (${role.label})`} className="py-1">
        <div className="px-3 pb-1 pt-1.5 text-[11.5px] text-fg-3">Only on tickets labelled…</div>
        <MenuRow onPick={() => (setOpen(false), onLabel?.(null))} on={!label}>Every ticket</MenuRow>
        {labels === null && <div className="mx-3 my-1.5 h-5 skeleton rounded-lg" />}
        {labels && "err" in labels && <p className="px-3 py-1.5 text-[12px] text-bad [overflow-wrap:anywhere]">Couldn't read the repo's labels: {labels.err}</p>}
        {labels && "list" in labels && (
          <div className="max-h-60 overflow-y-auto">
            {labels.list.map((l) => (
              <MenuRow key={l} onPick={() => (setOpen(false), onLabel?.(l))} on={l === label}>
                <span className="font-mono text-[12px]">{l}</span>
              </MenuRow>
            ))}
          </div>
        )}
      </div>
    }>
      <span className={cx(pill, onRemove ? "pr-1" : "pr-3")}>
        <button type="button" aria-haspopup="menu" aria-expanded={open} title={role.agent ? `${role.agent.name}: pick a label` : "Pick a label"} onClick={() => (setOpen(!open), onOpen?.())} className="inline-flex items-center gap-1.5">
          {body}
        </button>
        {onRemove && (
          <button type="button" aria-label={`Remove ${role.label}`} onClick={onRemove} className="hit-44 rounded-full p-1 text-fg-3 hover:text-fg">
            <X className="size-3" />
          </button>
        )}
      </span>
    </Popover>
  );
}

/** A button that opens the menu of roles to add: each with its agent, or dimmed when the team has no one in it. */
function RoleMenuButton({ roles, step, onPick, label, className }: { roles: FlowRole[]; step: FlowStep | null; onPick: (role: string) => void; label: ReactNode; className: string }) {
  const [open, setOpen] = useState(false);
  const shown = step ? roles : missingRoles(null).map((r) => roles.find((x) => x.role === r) ?? { role: r, label: r, agent: null });
  if (step && shown.length === 0) return null;
  return (
    <Popover open={open} onClose={() => setOpen(false)} menu={
      <div role="menu" aria-label="Add a role" className="p-1">
        {shown.map((r) => (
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
