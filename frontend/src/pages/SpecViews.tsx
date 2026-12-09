import { useState } from "react";
import { Link } from "react-router";
import { Check, CircleDot, ExternalLink, GitPullRequest, Play } from "lucide-react";
import { api, type Agent, type Task } from "../lib/api";
import { cx } from "../lib/format";
import { Sticker } from "../components/Sticker";
import { specProgress } from "../lib/issueOrder";
import { badgeText, deliveryWaits, deliveryOf, elsewhereNote, panelBadge, stageOf, ticketState, ticketsOf, waitsForYou, type DeliverySummary, type Stage } from "../lib/specViews";
import { barSegments, deliveryHeader, deliveryStateLine, ticketRows, type Segment } from "../lib/deliveryState";
import { isDeliverableSpec } from "../lib/standaloneTicket";
import { startDeliveryLabel } from "../lib/startDelivery";
import { uiGrillHold } from "../lib/uiGrill";
import { useAction } from "../lib/useAction";
import { DeliveryLine } from "../components/DeliveryLine";
import { ActionButton } from "../components/ActionButton";
import { ErrorLine } from "../components/Callout";
import { DesignWait } from "../components/DesignWait";
import { StartWarning } from "../components/StartWarning";
import { WorkflowLine } from "../components/WorkflowWarnings";
import { AgentLink, DeliveryButtons, SaidLine, useDeliveryActions } from "./TaskActions";

/* Pieces shared by the Issues page's Specs board (./SpecBoard) and a spec's own page, which opens with its Delivery timeline (`SpecPanel`). */

export const STAGE_TONE: Record<Stage, string> = { planned: "text-fg-3", delivery: "text-accent", ready: "text-warn", shipped: "text-merged", dropped: "text-fg-3" };
export const TONE_TEXT = { good: "text-good", accent: "text-accent", warn: "text-warn", muted: "text-fg-3" } as const;
export const TONE_BG = { good: "bg-good", accent: "bg-accent", warn: "bg-warn", muted: "bg-fg-3/40" } as const;

export type Ctx = { tasks: Task[]; deliveries: DeliverySummary[]; agentById: Map<string, Agent> };

/** Tickets done of all: the Delivery's own tickets when it has them (live), else the issue list's count. */
export function progressOf(spec: Task, d: DeliverySummary | null, tasks: Task[]) {
  // A standalone ticket's card is a ticket's: no progress bar.
  if (d?.standalone) return null;
  const ts = d?.tickets ?? [];
  return ts.length ? { done: ts.filter((t) => t.state === "closed").length, total: ts.length } : specProgress(spec, tasks);
}

export function Badge({ stage, d }: { stage: Stage; d: DeliverySummary | null }) {
  return <span className={cx("chip shrink-0 text-[11px]", STAGE_TONE[stage], stage === "delivery" && waitsForYou(d) && "text-warn")}>{badgeText(stage, d)}</span>;
}

export function Bar({ done, total, stage }: { done: number; total: number; stage: Stage }) {
  return (
    <div className="flex items-center gap-2">
      <div className="h-1.5 flex-1 overflow-hidden rounded-full bg-white/[0.08]" role="progressbar" aria-valuenow={done} aria-valuemax={total} aria-label="Tickets done">
        <div className={cx("h-full rounded-full", stage === "shipped" ? "bg-merged" : stage === "dropped" ? "bg-fg-3" : stage === "ready" ? "bg-warn" : "bg-accent")} style={{ width: `${total ? Math.round((done / total) * 100) : 0}%` }} />
      </div>
      <span className="shrink-0 font-mono text-[10.5px] text-fg-2">{done}/{total}</span>
    </div>
  );
}

/** The "Needs you", "waiting for the Lead" and "waiting for the design" lines of a Delivery, the same on the spec panel and the Delivery card. */
export function DeliveryWaits({ d, className }: { d: Parameters<typeof deliveryWaits>[0]; className?: string }) {
  return <>{deliveryWaits(d).map((l) => <div key={l.text} className={cx(TONE_TEXT[l.tone], className)}>{l.text}</div>)}</>;
}

export function Who({ d, agentById }: { d: DeliverySummary | null; agentById: Map<string, Agent> }) {
  // A standalone ticket's Delivery has no tickets: its Dev, while the Delivery runs and doesn't wait for the user.
  if (d?.standalone) {
    if (!d.agent_id || d.needs_human || !["running", "final_review", "final_fixes"].includes(d.state)) return null;
    const a = agentById.get(d.agent_id);
    return (
      <div className="flex min-w-0 items-center gap-1.5 text-[11.5px] text-fg-2">
        {a && <Sticker avatar={a.avatar} lead={a.role === "lead"} size={16} />}
        <span className="truncate"><span className="text-fg">{d.agent_name ?? "An agent"}</span> is on it</span>
      </div>
    );
  }
  const running = d?.tickets.filter((t) => t.agent_id) ?? [];
  // Waiting for CI: no agent is on it, Loft follows its CI on GitHub.
  const onCi = d?.tickets.filter((t) => t.waiting_for_ci) ?? [];
  if (!d || (!running.length && !onCi.length && !deliveryWaits(d).length)) return null;
  return (
    <div className="space-y-0.5 text-[11.5px] text-fg-2">
      {running.map((t) => {
        const a = agentById.get(t.agent_id!);
        return (
          <div key={t.number} className="flex min-w-0 items-center gap-1.5">
            {a && <Sticker avatar={a.avatar} lead={a.role === "lead"} shared={!!a.shared_by} size={16} />}
            <span className="truncate"><span className="text-fg">{t.agent_name ?? "An agent"}</span> on #{t.number} {t.title}</span>
          </div>
        );
      })}
      {onCi.map((t) => (
        <div key={t.number} className="flex min-w-0 items-center gap-1.5">
          <span className="min-w-0 truncate"><span className="font-mono text-[10.5px] text-fg-3">#{t.number}</span> {t.title}</span>
          <span className={cx("shrink-0 font-mono text-[10.5px]", TONE_TEXT[ticketState(t).tone])}>{ticketState(t).text}</span>
          <span className="shrink-0 font-mono text-[10px] text-fg-3" title="ci: pending">ci …</span>
        </div>
      ))}
      <DeliveryWaits d={d} />
    </div>
  );
}

const prUrl = (spec: Task, d: DeliverySummary | null) => (d?.pr && spec.github ? `https://github.com/${spec.github.repo}/pull/${d.pr}` : null);

const BADGE = { accent: "bg-accent/15 text-accent", bad: "bg-bad/15 text-bad", warn: "bg-warn/15 text-warn", good: "bg-good/15 text-good", muted: "bg-fg-3/15 text-fg-3" } as const;
const DOT = { accent: "bg-accent", bad: "bg-bad", warn: "bg-warn", good: "bg-good", muted: "bg-fg-3" } as const;
const SEGMENT: Record<Segment, string> = { done: "bg-good", active: "bg-accent", ci: "bg-accent/45", you: "bg-warn", todo: "bg-ink-600" };

/** A spec's Delivery on its own page: where it stands, its buttons, a segment per ticket, then every ticket with its
 *  verdicts, its state and who has it, and the workflows warning. Pause, Resume, Reopen and Start delivery show on an
 *  open spec on GitHub, as the server allows them. */
export function SpecPanel({ spec, openTicket, reload, ...c }: Ctx & { spec: Task; openTicket: (id: string) => void; reload: () => void }) {
  const d = deliveryOf(spec, c.deliveries), stage = stageOf(spec, d), p = progressOf(spec, d, c.tasks), url = prUrl(spec, d);
  const own = ticketsOf(spec, d, c.tasks); // d.tickets' order when it has them, else the spec's sub-issues
  const controls = isDeliverableSpec(spec);
  const a = useDeliveryActions(spec, reload);
  const starting = useAction();
  const [warn, setWarn] = useState(false);
  const start = () => {
    setWarn(false);
    starting.run(async () => {
      try {
        await api.startIssueDelivery(spec.id);
      } finally {
        reload();
      }
    });
  };
  const hold = uiGrillHold(d);
  const badge = panelBadge(stage, d);
  const line = deliveryStateLine(d);
  // A running Delivery's rows say what each ticket waits on: no reason line.
  const reason = line && line.tone !== "ci" && line.tone !== "running" && stage === "delivery" ? deliveryHeader(line).reason : "";
  const segments: Segment[] = d?.tickets.length ? barSegments(d) : p ? Array.from({ length: p.total }, (_, i) => (i < p.done ? "done" : "todo")) : [];
  // Paused or stalled, the tickets in play don't move.
  const still = ["paused", "stalled"].includes(d?.state_line?.tone ?? d?.state ?? "");
  const who = new Map(ticketRows(d).map((r) => [r.ticket.number, r.who]));
  const rows = own.map((x, i) => ({ x, who: d?.tickets[i] ? who.get(d.tickets[i].number) ?? null : null }));
  return (
    <section className="panel @container grid min-w-0 gap-3.5 p-4" aria-label="Delivery">
      <div className="flex items-start gap-2">
        <div className="flex min-h-[30px] min-w-0 flex-1 flex-wrap items-center gap-x-2 gap-y-1.5">
          <div className="eyebrow">Delivery</div>
          <span className={cx("inline-flex items-center gap-1.5 rounded-full py-0.5 pr-2.5 pl-2 text-[12px] font-medium whitespace-nowrap", BADGE[badge.tone])} data-delivery-badge={badge.tone}>
            <span className={cx("size-[7px] rounded-full", DOT[badge.tone], badge.live && "motion-safe:animate-[pulse-soft_1.8s_ease-in-out_infinite]")} />
            {badge.text}
          </span>
          {url && <a href={url} target="_blank" rel="noreferrer" className="chip gap-1 text-[11px] whitespace-nowrap hover:text-fg"><GitPullRequest className="size-3" /> Spec PR #{d!.pr} <ExternalLink className="size-3" /></a>}
        </div>
        {controls && (d?.started ? <DeliveryButtons d={d} a={a} /> : (
          <ActionButton icon={<Play className="size-3.5" />} pending={starting.busy} pendingLabel={startDeliveryLabel(true)} disabled={!!hold} title={hold?.title} onClick={d?.waits_on?.length ? () => setWarn(true) : start}>
            {startDeliveryLabel(false)}
          </ActionButton>
        ))}
      </div>
      {stage === "planned" && !hold && <div className="-mt-1.5 text-[12.5px] text-fg-3">Not started: no ticket has been handed to an agent yet.</div>}
      {controls && hold && (
        <Link to={`/agents/${hold.agent_id}`} title={hold.title} className="-mt-1.5 text-[12.5px] text-accent hover:underline" data-ui-grill-hold>
          {hold.label}
        </Link>
      )}
      {d?.design_wait && <DesignWait wait={d.design_wait} spec={spec.github?.number} started={d.started} className="-mt-1.5" />}
      {line?.tone === "ci" && stage === "delivery" && <DeliveryLine d={d} className="-mt-1.5" />}
      {reason && (
        <div className={cx("-mt-1.5 text-[12.5px]", line?.tone === "stalled" ? "text-bad" : line?.tone === "needs_you" ? "text-warn" : "text-fg-2")}>
          {line?.href ? <a href={line.href} target="_blank" rel="noreferrer" className="underline">{reason}</a> : reason}
        </div>
      )}
      {stage === "ready" && <div className="-mt-1.5 text-[12.5px] text-warn">{d?.can_reopen ? "Done, but tickets published since are open: Reopen delivery builds them." : "Marked ready: waiting for you to merge."}</div>}
      {warn && !!d?.waits_on?.length && <StartWarning waits={d.waits_on} onStart={start} startPending={starting.busy} onCancel={() => setWarn(false)} onStarted={reload} />}
      <SaidLine said={a.said} />
      <ErrorLine error={a.error ?? starting.error} />
      {d?.behind && <div className="text-[12.5px] text-warn" data-delivery-behind>{d.behind.count} behind {d.behind.base}: the Dev merges it in before submitting.</div>}
      {d?.draft_again && <div className={`text-[12.5px] ${d.draft_again.ok ? "text-fg-3" : "text-warn"}`} data-delivery-draft-again>{d.draft_again.text}</div>}
      {d?.no_ci?.map((l) => <div key={l} className="text-[12.5px] text-warn" data-delivery-no-ci>{l}</div>)}
      {segments.length > 0 && (
        <div className="flex items-center gap-2">
          <div className="flex h-1.5 flex-1 gap-[3px]" role="img" aria-label={`${p?.done ?? 0} of ${segments.length} tickets done`}>
            {segments.map((x, i) => <i key={i} className={cx("flex-1 rounded-full", still && x === "active" ? "bg-fg-3" : SEGMENT[x])} />)}
          </div>
          <span className="shrink-0 font-mono text-[10.5px] text-fg-2">{p?.done ?? 0}/{segments.length}</span>
        </div>
      )}
      {rows.length > 0 && (
        <ol className="ml-2 grid border-l border-line pl-4">
          {rows.map(({ x, who }) => {
            const l = ticketState(x);
            const verdicts = Object.entries(x.verdicts);
            return (
              <li key={x.key} className="relative -ml-[25px] grid grid-cols-[16px_46px_minmax(0,1fr)_auto] items-center gap-x-2 gap-y-0.5 rounded-md px-1.5 py-1 text-[12.5px] hover:bg-white/[0.04] @min-[521px]:grid-cols-[16px_46px_minmax(10rem,1fr)_auto_auto_150px]">
                <span className={cx("grid size-4 place-items-center rounded-full", TONE_BG[l.tone], l.tone === "muted" ? "text-fg-3" : "text-ink-950")}>
                  {x.state === "closed" ? <Check className="size-3" /> : x.current ? <CircleDot className="size-3" /> : null}
                </span>
                <span className="font-mono text-[10.5px] text-fg-3">{x.number !== null && `#${x.number}`}</span>
                {x.taskId ? (
                  <button onClick={() => openTicket(x.taskId!)} className={cx("col-[3/-1] truncate text-left after:absolute after:inset-0 after:content-[''] @min-[521px]:col-auto", x.state === "closed" ? "text-fg-3" : "text-fg")}>{x.title}</button>
                ) : (
                  <span className={cx("col-[3/-1] truncate @min-[521px]:col-auto", x.state === "closed" ? "text-fg-3" : "text-fg")}>{x.title}</span>
                )}
                {verdicts.length > 0 && (
                  <span className="col-[3/-1] flex flex-wrap gap-x-2 font-mono text-[10px] @min-[521px]:col-auto">
                    {verdicts.map(([role, v]) => <span key={role} className={cx("whitespace-nowrap", v === "pass" ? "text-good" : "text-fg-3")} title={`${role}: ${v}`}>{role} {v === "pass" ? "✓" : "…"}</span>)}
                  </span>
                )}
                <span className={cx("col-[3/-1] font-mono text-[10.5px] @min-[521px]:col-[5/6]", TONE_TEXT[still && l.tone === "accent" ? "muted" : l.tone])} title={x.waiting ?? undefined}>{l.text}</span>
                <span className={cx("relative z-10 col-[3/-1] flex min-w-0 justify-self-start @min-[521px]:col-start-6", !who && "hidden @min-[521px]:flex")}>
                  {who?.kind === "agent" && <AgentLink id={who.id} name={who.name} agentById={c.agentById} />}
                  {who?.kind === "ci" && (d?.checks_url ? <a href={d.checks_url} target="_blank" rel="noreferrer" className="inline-flex items-center gap-1 text-[12px] whitespace-nowrap text-fg-3 hover:text-fg hover:underline">GitHub checks <ExternalLink className="size-3" /></a> : <span className="text-[12px] text-fg-3">GitHub checks</span>)}
                  {who?.kind === "you" && <span className="text-[12px] text-warn">You</span>}
                  {who?.kind === "lead" && <span className="text-[12px] text-fg-3">The Lead</span>}
                </span>
                {x.waiting && <span className="col-[3/-1] text-[12px] text-fg-3">{x.waiting}</span>}
                {x.state === "elsewhere" && x.skipped && <span className="col-[3/-1] text-[12px] text-fg-3">{elsewhereNote(x.skipped)}</span>}
              </li>
            );
          })}
        </ol>
      )}
      {d?.workflows && <WorkflowLine check={d.workflows} />}
    </section>
  );
}
