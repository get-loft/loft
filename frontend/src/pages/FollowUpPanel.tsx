import { useEffect, useState } from "react";
import { Link } from "react-router";
import { Play, RotateCcw, UserRound, X } from "lucide-react";
import { api, type Agent, type FixChoice, type Task } from "../lib/api";
import { answerPath, closingOf, rewriteOf, SEVERITIES, seenTimes, severityOf, type Severity } from "../lib/followUps";
import { isSpec } from "../lib/issueOrder";
import { relTime } from "../lib/time";
import { cx } from "../lib/format";
import { errorText, useAction } from "../lib/useAction";
import { ActionButton } from "../components/ActionButton";
import { ErrorLine } from "../components/Callout";
import { Dialog } from "../components/Dialog";
import { SavedSegmented } from "../components/PriorityControl";
import { RunIndicator } from "../components/RunTimer";
import { severityText } from "../components/SeverityChip";
import { Sticker } from "../components/Sticker";

const FIELD = "w-full resize-none rounded-xl border border-line-strong bg-ink-850 px-3 py-2 text-[13px] outline-none placeholder:text-fg-3";

/** An agent's sticker and name, as it's called now (or was then, when it's gone). */
function Finder({ id, name, agentById }: { id: string; name: string; agentById: Map<string, Agent> }) {
  const a = agentById.get(id);
  return (
    <>
      {a && <Sticker avatar={a.avatar} lead={a.role === "lead"} shared={!!a.shared_by} size={14} className="mx-0.5 inline-block align-[-2px]" />}
      <span className="text-fg-2">{a?.name ?? (name || "an agent")}</span>
    </>
  );
}

/** A Follow-up's panel on its page, under the header. Open: who found it, on which ticket of which spec, how many times it was
 *  seen, its severity (saved at once, into the thread), Start delivery, Fix in this Delivery while a spec of the project has
 *  its PR open (#741), which asks which spec, and Dismiss, which asks why. After Start delivery (#740) or Fix, while the
 *  project's Lead checks it and writes the ticket: what it's doing, or its question for the user. Closed:
 *  how (dismissed by the user, with their reason, closed by an agent that saw it no longer happen, or by the Lead after
 *  Start delivery, with why), and Reopen. Once the Lead wrote the ticket it isn't a Follow-up, and its page shows the
 *  ticket's Delivery instead. */
export function FollowUpPanel({ task, tasks, agentById }: { task: Task; tasks: Task[]; agentById: Map<string, Agent> }) {
  const [asking, setAsking] = useState(false);
  const [fixing, setFixing] = useState(false);
  const reopen = useAction();
  const start = useAction();
  // Start's answer, shown until the page's copy of the issue catches up (the server's event).
  const [started, setStarted] = useState<Task | null>(null);
  useEffect(() => setStarted(null), [task.updated_at]);
  const t = started && !task.follow_up?.rewrite && task.state === "open" ? started : task;
  const f = t.follow_up;
  const rewrite = rewriteOf(t);
  // Fix in this Delivery shows only while a spec of the project has its PR open: read when it can be offered again (not
  // on every edit, like a severity save), when the project changes, and after a refusal (the spec PR merged meanwhile).
  // Its dialog starts from these.
  const [choices, setChoices] = useState<FixChoice[]>([]);
  const [reads, setReads] = useState(0);
  const offers = t.state === "open" && !rewrite;
  useEffect(() => {
    if (!offers) return setChoices([]);
    let live = true;
    api.fixChoices(task.id).then((r) => live && setChoices(r.choices ?? []), () => live && setChoices([]));
    return () => {
      live = false;
    };
  }, [task.id, task.project, offers, reads]);

  if (t.state === "closed") {
    const c = closingOf(t);
    return (
      <section className="panel p-4" aria-label="Follow-up">
        <div className="flex flex-wrap items-center justify-between gap-x-3 gap-y-2">
          <div className="min-w-0 flex-1">
            <div className="text-[14px] font-medium">Follow-up · {c.kind === "dismissed" ? "dismissed" : "closed"}</div>
            <div className="mt-0.5 text-[12.5px] text-fg-3 [overflow-wrap:anywhere]">
              {c.kind === "dismissed" ? (
                c.reason ? <>You dismissed it {relTime(c.at)}: {`“${c.reason}”`}</> : <>You dismissed it {relTime(c.at)}.</>
              ) : c.kind === "no_longer" ? (
                <><Finder id={c.by} name={c.name} agentById={agentById} /> says it no longer happens, at <span className="font-mono text-fg-2">{c.commit}</span>.</>
              ) : c.kind === "lead" ? (
                <><Finder id={c.by} name={c.name} agentById={agentById} />: {c.reason}</>
              ) : (
                <>Closed {relTime(t.completed_at ?? t.updated_at)}.</>
              )}
            </div>
          </div>
          <ActionButton variant="secondary" className="max-md:h-11" icon={<RotateCcw className="size-3.5" />} pending={reopen.busy} pendingLabel="Reopening…" onClick={() => reopen.run(() => api.updateTask(t.id, { status: "inbox" }))}>
            Reopen
          </ActionButton>
        </div>
        <ErrorLine error={reopen.error} className="mt-2" />
      </section>
    );
  }

  if (rewrite?.phase === "working") {
    return (
      <section className="rounded-2xl border border-accent/25 bg-accent/[0.05] p-4" aria-label="Follow-up" data-rewrite="working">
        <div className="text-[14px] font-medium">Follow-up → ticket</div>
        <div className="mt-1">
          <RunIndicator
            running
            startedAt={rewrite.at}
            status={`${agentById.get(rewrite.lead)?.name ?? (rewrite.leadName || "The Lead")} is checking it still happens and ${rewrite.spec ? `adding it to ${rewrite.spec}` : "writing the ticket"}…`}
            wrap
          />
        </div>
        <div className="text-[12.5px] text-fg-3">{rewrite.spec ? "The spec's Delivery builds it once the ticket is written." : "The Delivery starts on its own when the ticket is ready."}</div>
      </section>
    );
  }

  if (rewrite?.phase === "asking") {
    return (
      <section className="panel border-warn/35 p-4" aria-label="Follow-up" data-rewrite="asking">
        <div className="flex items-start gap-2.5">
          <UserRound className="mt-0.5 size-4 shrink-0 text-warn" aria-hidden />
          <div className="min-w-0 flex-1">
            <div className="text-[14px] font-medium text-warn">Needs you</div>
            <div className="mt-0.5 text-[12.5px] text-fg-2 [overflow-wrap:anywhere]">
              {agentById.get(rewrite.lead)?.name ?? (rewrite.leadName || "The Lead")} asks: {rewrite.question || "it needs your answer."}
            </div>
            <Link to={answerPath(t)} className="btn mt-2.5 hit-44 max-md:h-11">Answer in Needs you</Link>
          </div>
        </div>
      </section>
    );
  }

  const spec = f?.spec_id ? tasks.find((x) => x.id === f.spec_id) : undefined;
  const seen = seenTimes(f);
  const last = f?.seen_again?.at(-1);
  return (
    <section className="rounded-2xl border border-accent/25 bg-accent/[0.05] p-4" aria-label="Follow-up">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="min-w-0 flex-1 max-md:basis-full">
          <div className="text-[14px] font-medium">Follow-up</div>
          <div className="mt-0.5 text-[12.5px] text-fg-3 [overflow-wrap:anywhere]">
            {f?.found_by || f?.found_by_name ? (
              <span>
                Found by <Finder id={f.found_by} name={f.found_by_name} agentById={agentById} />
                {f.ticket > 0 && <> on <span className="font-mono text-fg-2">{`#${f.ticket}`}</span></>}
                {spec && isSpec(spec) && <> of spec {spec.title}</>}
              </span>
            ) : (
              <span>Handed in {relTime(t.created_at)}</span>
            )}
            {seen && (
              <>
                <span className="max-md:hidden"> · </span>
                {/* On a phone it has its own line: "Seen 3 times, last on #419 12m ago". */}
                <span className="max-md:block max-md:first-letter:uppercase">
                  {seen}
                  {last && <>, last{last.ticket > 0 && <> on <span className="font-mono text-fg-2">{`#${last.ticket}`}</span></>} {relTime(last.at)}</>}
                </span>
              </>
            )}
          </div>
        </div>
        <SavedSegmented<Severity>
          label="Severity"
          what="severity"
          options={SEVERITIES}
          value={severityOf(t)}
          save={(s) => api.setSeverity(t.id, s)}
          tone={severityText}
          rowClassName="gap-x-2 max-md:justify-between"
          className="max-md:w-full"
        />
      </div>
      <div className="mt-3.5 flex flex-wrap gap-2">
        <ActionButton
          className={cx("max-md:h-11", start.busy && "animate-breathe")}
          icon={<Play className="size-3.5" />}
          pending={start.busy}
          pendingLabel="Starting…"
          onClick={() => start.run(async () => setStarted((await api.startFollowUp(t.id)).task))}
        >
          Start delivery
        </ActionButton>
        {choices.length > 0 && (
          <button className="btn hit-44 max-md:h-11" disabled={start.busy} onClick={() => setFixing(true)}>
            Fix in this Delivery
          </button>
        )}
        <button className="btn-ghost hit-44 max-md:h-11" disabled={start.busy} onClick={() => setAsking(true)}>
          <X className="size-3.5" /> Dismiss
        </button>
      </div>
      <div className="mt-2 text-[12.5px] text-fg-3">Start delivery: the Lead checks it still happens, rewrites it as a ticket and its Delivery starts.</div>
      <ErrorLine error={start.error} className="mt-2" />
      {asking && <DismissDialog id={t.id} onClose={() => setAsking(false)} />}
      {fixing && <FixDialog id={t.id} first={choices} onClose={() => setFixing(false)} onFixed={setStarted} onRefused={() => setReads((n) => n + 1)} />}
    </section>
  );
}

const choiceKey = (c: FixChoice) => `${c.repo}#${c.spec}`;

/** Fix in this Delivery (#741) always asks which spec: one choice per spec of the project whose PR is open, the one whose
 *  Delivery found it first and picked, each with where its Delivery is. The same from its page and its Needs you item;
 *  `onFixed` gets the issue as the Lead has it. A refusal (the spec PR merged meanwhile) stays in the dialog, whose
 *  choices are read again (the refused spec leaves, and nothing else is picked for the user), and `onRefused` has the
 *  page or Needs you read theirs again. With `first` (the page's own, just read), it starts from them, and reads them
 *  only after a refusal. */
export function FixDialog({ id, first, onClose, onFixed, onRefused }: { id: string; first?: FixChoice[]; onClose: () => void; onFixed?: (t: Task) => void; onRefused?: () => void }) {
  const [choices, setChoices] = useState<FixChoice[] | null>(first ?? null);
  const [unread, setUnread] = useState<string | null>(null);
  const [picked, setPicked] = useState<string | null>(first?.[0] ? choiceKey(first[0]) : null);
  const [reads, setReads] = useState(0);
  const fix = useAction();
  useEffect(() => {
    if (first && reads === 0) return;
    let live = true;
    api.fixChoices(id).then(
      (r) => {
        if (!live) return;
        const cs = r.choices ?? [];
        setChoices(cs);
        setPicked((p) => (p === null ? (reads === 0 && cs[0] ? choiceKey(cs[0]) : null) : cs.some((c) => choiceKey(c) === p) ? p : null));
      },
      (e) => live && (setChoices([]), setUnread(errorText(e))),
    );
    return () => {
      live = false;
    };
  }, [id, reads]);
  const choice = choices?.find((c) => choiceKey(c) === picked);
  return (
    <Dialog title="Fix in which Delivery?" onClose={onClose} className="space-y-4 p-5">
      <div>
        <h3 className="text-[15px] font-medium">Fix in which Delivery?</h3>
        <p className="mt-1 text-[13px] text-fg-2">The Lead checks it still happens and adds it as one more ticket of that spec.</p>
      </div>
      <div role="radiogroup" aria-label="Spec" className="grid gap-2">
        {choices === null && <div className="h-14 skeleton rounded-xl" />}
        {choices?.length === 0 && !unread && <p className="text-[13px] text-fg-3">No spec of this project has its PR open any more.</p>}
        {choices?.map((c) => {
          const on = choiceKey(c) === picked;
          return (
            <label key={choiceKey(c)} className={cx("flex cursor-pointer items-start gap-2.5 rounded-xl border px-3 py-2.5", on ? "border-accent/50 bg-accent/[0.04]" : "border-line")} data-fix-choice={c.spec}>
              <input type="radio" name={`fix-${id}`} checked={on} onChange={() => setPicked(choiceKey(c))} className="peer sr-only" />
              <span aria-hidden className={cx("mt-0.5 size-3.5 shrink-0 rounded-full peer-focus-visible:outline-2 peer-focus-visible:outline-offset-2 peer-focus-visible:outline-accent", on ? "border-4 border-accent" : "border-[1.5px] border-fg-3")} />
              <span className="min-w-0 flex-1">
                <span className="flex items-start justify-between gap-2">
                  <span className="text-[13px] [overflow-wrap:anywhere]">{c.title}</span>
                  {c.found_it && <span className="chip shrink-0 text-[10.5px]">found it</span>}
                </span>
                <span className="mt-0.5 block font-mono text-[10.5px] text-fg-3 [overflow-wrap:anywhere]">{c.line}</span>
              </span>
            </label>
          );
        })}
      </div>
      <div className="flex justify-end gap-2">
        <button className="btn-ghost" onClick={onClose}>Cancel</button>
        <ActionButton
          pending={fix.busy}
          pendingLabel="Adding…"
          disabled={!choice}
          onClick={() =>
            choice &&
            fix.run(async () => {
              const r = await api.fixFollowUp(id, choice.repo, choice.spec).catch((e) => {
                setReads((n) => n + 1);
                onRefused?.();
                throw e;
              });
              onClose();
              onFixed?.(r.task);
            })
          }
        >
          Fix in this Delivery
        </ActionButton>
      </div>
      <ErrorLine error={fix.error ?? unread} />
    </Dialog>
  );
}

/** Dismiss asks first: it closes the Follow-up as not planned and takes it out of Needs you, with the reason, maybe none.
 *  The same from its page and from its Needs you item; `onDismissed` runs once it's closed. */
export function DismissDialog({ id, onClose, onDismissed }: { id: string; onClose: () => void; onDismissed?: () => void }) {
  const [reason, setReason] = useState("");
  const dismiss = useAction();
  return (
    <Dialog title="Dismiss this Follow-up?" size="sm" onClose={onClose} className="space-y-4 p-5">
      <h3 className="text-[15px] font-medium">Dismiss this Follow-up?</h3>
      <p className="text-[13px] text-fg-2">It closes as not planned and leaves Needs you. You can reopen it.</p>
      <textarea autoFocus value={reason} onChange={(e) => setReason(e.target.value)} rows={2} placeholder="Why (optional)" aria-label="Why (optional)" className={FIELD} />
      <div className="flex justify-end gap-2">
        <button className="btn-ghost" onClick={onClose}>Cancel</button>
        <ActionButton pending={dismiss.busy} pendingLabel="Dismissing…" onClick={() => dismiss.run(async () => { await api.dismissFollowUp(id, reason.trim()); onClose(); onDismissed?.(); })}>
          Dismiss
        </ActionButton>
      </div>
      <ErrorLine error={dismiss.error} />
    </Dialog>
  );
}
