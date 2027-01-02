import { Fragment, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { Link } from "react-router";
import { api } from "../lib/api";
import { cx } from "../lib/format";
import { AT_ONCE_REFUSED, FINISHED_SHOWN, helperState, helperTerm, jobResult, jobTerm, jobTimes, MAX_AT_ONCE, REMOVE_ON_WINDOWS, runningLine, systemName, waitsForPaused, type HeavyJob, type HeavyJobsView, type HelperMac } from "../lib/heavyJobs";
import { fmtSpan } from "../lib/time";
import { errorText, useAction } from "../lib/useAction";
import { useNow } from "../lib/useNow";
import { useAgents } from "../hooks/lists";
import { useHeavyJobs } from "../hooks/useHeavyJobs";
import { ErrorLine } from "../components/Callout";
import { Dialog } from "../components/Dialog";
import { toast } from "../components/FloatingBar";
import { LiveDot } from "../components/LoftCiRun";
import { SettingsCard } from "../components/SettingsCard";
import { SlotsField } from "../components/SlotsField";
import { Chip, StateChip } from "../components/StateChip";
import { Sticker } from "../components/Sticker";
import { AddHelperMac } from "./AddHelperMac";
import { MoveJob } from "./MoveJob";
import { RentedComputers } from "./RentedComputers";
import { CodeBlock } from "./agents/Components";

const FOCUS = "focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-accent";

/** Settings › Heavy jobs: this Mac with the helper computers, each with how many heavy jobs it runs at once, and the jobs that
 *  run, wait and ended, live. */
export function HeavyJobs() {
  const { jobs, failed, reload, retry } = useHeavyJobs();
  const [adding, setAdding] = useState(false);
  return (
    <>
      <SettingsCard
        id="heavy-macs"
        title="Computers"
        description="How many heavy jobs each computer runs at once. The others wait their turn, and teams take turns."
        stackAction
        action={<button type="button" className={cx("btn shrink-0 max-sm:h-11 max-sm:w-full max-sm:justify-center", FOCUS)} disabled={!jobs} onClick={() => setAdding(true)}>+ Add a computer</button>}
      >
        {jobs ? <Computers jobs={jobs} onSaved={reload} /> : failed ? <p className="text-[12.5px] text-fg-3">Your computers show here once Loft can read its heavy jobs.</p> : <Loading what="your computers" />}
      </SettingsCard>
      {jobs ? jobs.rent && <RentedComputers rent={jobs.rent} running={jobs.running} onChanged={reload} /> : !failed && <SettingsCard id="heavy-rent" title="Rented computers" loading />}
      <Jobs jobs={jobs} failed={failed} onChanged={reload} onRetry={retry} />
      {adding && jobs && <AddHelperMac jobs={jobs} onChanged={reload} onClose={() => setAdding(false)} />}
    </>
  );
}

const Loading = ({ what }: { what: string }) => (
  <div className="space-y-2" aria-busy="true" aria-label={`Loading ${what}`}>
    {[0, 1].map((n) => <div key={n} className="skeleton h-10 rounded-lg" />)}
  </div>
);

/** A computer's row, with the jobs it runs now. Its number is saved on its own, not with the page's Save. */
function ComputerRow({ jobs, name, chip, sub, runs, atOnce, save: send, onSaved, helper }: { jobs: HeavyJobsView; name: string; chip: ReactNode; sub: string; runs: HeavyJob[]; atOnce: number; save: (n: number) => Promise<unknown>; onSaved: () => void; helper?: HelperMac }) {
  // The number just saved, until the queue is read again.
  const [saved, setSaved] = useState<{ n: number; read: HeavyJobsView } | null>(null);
  const save = useAction();
  const pause = useAction();
  const [removing, setRemoving] = useState(false);
  const verb = helper?.paused ? "Resume" : "Pause";
  const turn = (m: HelperMac) =>
    pause.run(async () => {
      try {
        await api.pauseHelper(m.id, !m.paused);
      } catch (e) {
        throw new Error(`Couldn't ${verb.toLowerCase()} ${name}: ${errorText(e)}`);
      }
      onSaved();
    });
  const choose = (n: number) =>
    save.run(async () => {
      await send(n);
      setSaved({ n, read: jobs });
      onSaved();
      return true;
    });
  return (
    <li className="space-y-2 border-t border-line py-2.5 first:border-0 first:pt-0 last:pb-0">
      <div className="flex items-center gap-2.5 max-sm:flex-wrap">
        <div className="min-w-0 flex-1 max-sm:basis-full">
          <div className="flex flex-wrap items-center gap-2 text-[13.5px] font-medium">
            <span className="min-w-0 [overflow-wrap:anywhere]">{name}</span>
            {chip}
          </div>
          <div className="text-[12px] text-fg-3">{sub}</div>
          {runs.map((j) => (
            <div key={j.id} className="truncate font-mono text-[12px] text-fg-2" title={j.command}>{j.agent_name} · {j.command}</div>
          ))}
        </div>
        <SlotsField
          value={saved?.read === jobs ? saved.n : atOnce}
          max={MAX_AT_ONCE}
          label="at once"
          name={`Heavy jobs at once on ${name}`}
          refused={AT_ONCE_REFUSED}
          busy={save.busy}
          invalid={!!save.error}
          className={cx(save.error && "border-bad/60")}
          onChoose={choose}
          onRefuse={save.setError}
        />
        {helper && (
          <div className="flex shrink-0 items-center gap-1 max-sm:ml-auto">
            {/* Not disabled meanwhile, which would take the keyboard's focus away: a second press does nothing. */}
            <button
              type="button"
              className={cx("btn max-sm:h-11", FOCUS, pause.busy && "animate-breathe")}
              aria-label={`${verb} ${name}`}
              aria-busy={pause.busy}
              onClick={() => void turn(helper)}
            >
              {verb}
            </button>
            <button type="button" className={cx("btn-ghost max-sm:h-11", FOCUS)} aria-label={`Remove ${name}`} onClick={() => setRemoving(true)}>Remove</button>
          </div>
        )}
      </div>
      <ErrorLine error={save.error} />
      <ErrorLine error={pause.error} />
      {helper && removing && <RemoveDialog mac={helper} line={helper.system === "windows" ? REMOVE_ON_WINDOWS : jobs.remove_line} onRemoved={onSaved} onClose={() => setRemoving(false)} />}
    </li>
  );
}

function Computers({ jobs, onSaved }: { jobs: HeavyJobsView; onSaved: () => void }) {
  // "Last seen 3h ago" goes on.
  useNow(30_000, jobs.helpers.some((m) => m.state === "offline"));
  // A quick command takes no place, so it isn't among a computer's jobs.
  const placed = jobs.running.filter((j) => !j.quick);
  const here = placed.filter((j) => !j.helper);
  return (
    <ul>
      <ComputerRow jobs={jobs} name={jobs.mac} chip={<Chip className="font-normal">This Mac</Chip>} sub={runningLine(here.length)} runs={here} atOnce={jobs.at_once} save={api.saveHeavyJobs} onSaved={onSaved} />
      {jobs.helpers.map((m) => {
        const is = helperState(m);
        return <ComputerRow key={m.id} jobs={jobs} name={m.name} chip={<><Chip className="font-normal">{systemName(m.system)}</Chip><StateChip {...is} /></>} sub={is.sub} runs={placed.filter((j) => j.helper === m.id)} atOnce={m.at_once} save={(n) => api.saveHelper(m.id, n)} onSaved={onSaved} helper={m} />;
      })}
    </ul>
  );
}

function Jobs({ jobs, failed, onChanged, onRetry }: { jobs: HeavyJobsView | null; failed: string | null; onChanged: () => void; onRetry: () => void }) {
  const [error, setError] = useState<string | null>(null);
  // The job whose menu is open.
  const [moving, setMoving] = useState<HeavyJob | null>(null);
  useEffect(() => {
    if (!moving || !jobs || jobs.waiting.some((j) => j.id === moving.id)) return;
    setMoving(null);
    const is = jobs.running.some((j) => j.id === moving.id) ? "started" : jobs.finished.find((j) => j.id === moving.id)?.state === "cancelled" ? "was cancelled" : "ended";
    setError(`${moving.agent_name}'s heavy job ${is} meanwhile, so it stays as it is.`);
  }, [jobs, moving]);
  const line = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (error) line.current?.scrollIntoView?.({ block: "nearest" });
  }, [error]);
  const all = useRef<HTMLDivElement>(null);
  // The job whose row has the focus, or its menu or question, read before this render may take that row away: the focus
  // then goes to the job's new row.
  const had = moving?.id ?? (all.current?.contains(document.activeElement) ? document.activeElement!.closest<HTMLElement>("[data-job-id]")?.dataset.jobId : undefined);
  useLayoutEffect(() => {
    if (!had || document.activeElement !== document.body) return;
    const row = [...all.current!.querySelectorAll<HTMLElement>("[data-job-id]")].find((r) => r.dataset.jobId === had);
    (row ?? all.current!).focus({ preventScroll: true });
  });
  const now = useNow(1000, !!jobs && jobs.running.length + jobs.waiting.length > 0);
  const list = (title: string, rows: HeavyJob[]) =>
    rows.length > 0 && (
      <div>
        <h4 className="eyebrow">{title}</h4>
        <ul>
          {rows.map((j, i) => <JobRow key={j.id} job={j} paused={waitsForPaused(j, jobs?.helpers ?? [])} place={i + 1} now={now} jobs={jobs!} moving={moving?.id === j.id} onMoving={(on) => setMoving(on ? j : null)} onError={setError} onChanged={onChanged} />)}
        </ul>
      </div>
    );
  return (
    <SettingsCard id="heavy-jobs" title="Jobs">
      {failed ? (
        <ErrorLine error={`Couldn't read the heavy jobs: ${failed}`} onRetry={onRetry} className="max-sm:[&_button]:h-11" />
      ) : !jobs ? (
        <Loading what="the heavy jobs" />
      ) : (
        <div ref={all} tabIndex={-1} role="group" aria-label="Heavy jobs" className="space-y-4 outline-none">
          {jobs.running.length + jobs.waiting.length + jobs.finished.length === 0 && (
            <p className="text-[12.5px] text-fg-3">
              No heavy job yet. A heavy job is a long command an agent gives to Loft, such as a render or a game test. Loft runs it on a computer that has room, and it shows here while it runs or waits.
            </p>
          )}
          {list(`Running · ${jobs.running.length}`, jobs.running)}
          {/* Beside the jobs that wait, as the card's top may be far off the screen. */}
          {error && <div ref={line} className="scroll-my-20"><ErrorLine error={error} className="[overflow-wrap:anywhere]" /></div>}
          {list(`Waiting · ${jobs.waiting.length}`, jobs.waiting)}
          {list("Finished", jobs.finished.slice(0, FINISHED_SHOWN))}
        </div>
      )}
    </SettingsCard>
  );
}

/** One job: the live dot or its place, its agent with its times, its command, its computer, and Cancel or how it ended. `paused`:
 *  the computer it waits for is. One that waits can be moved, `moving` while that menu is open. On a phone the computer is beside the agent, the times have a line of their own and the command wraps. */
function JobRow({ job: j, jobs, paused, place, now, moving, onMoving, onError, onChanged }: { job: HeavyJob; jobs: HeavyJobsView; paused: boolean; place: number; now: number; moving: boolean; onMoving: (on: boolean) => void; onError: (why: string | null) => void; onChanged: () => void }) {
  const [asking, setAsking] = useState(false);
  const cancel = useAction();
  const live = j.state === "running" || j.state === "waiting";
  // One that never started has no computer.
  const mac = j.state !== "waiting" && j.started_at && j.mac;
  const times = jobTimes(j, now);
  const stop = () =>
    cancel.run(async () => {
      onError(null);
      try {
        await api.cancelHeavyJob(j.id);
      } catch (e) {
        onError(`Couldn't cancel ${j.agent_name}'s ${jobTerm(j)}: ${errorText(e)}`);
      }
      setAsking(false);
      onChanged();
    });
  return (
    <li className={cx("flex items-center gap-2.5 border-t border-line py-2.5 text-[13.5px] first:border-0 max-sm:flex-wrap max-sm:items-start max-sm:gap-2", FOCUS)} tabIndex={-1} data-heavy-job={j.state} data-job-id={j.id}>
      <span className="flex h-6 w-5 shrink-0 items-center justify-center font-mono text-[11px] text-fg-3 tabular-nums">
        {j.state === "running" && <><LiveDot /><span className="sr-only">Running</span></>}
        {j.state === "waiting" && <><span className="sr-only">Place </span>{place}</>}
      </span>
      <AgentFace id={j.agent_id} name={j.agent_name} />
      <div className="min-w-0 flex-1">
        <div className="[overflow-wrap:anywhere]">
          {j.agent_name}
          {j.quick && <Chip className="ml-1.5 font-normal">Quick</Chip>}
          <span className="font-mono text-[11px] text-fg-3 tabular-nums">
            {mac && <span className="sm:hidden">{` ·\u00a0${mac}`}</span>}
            {times.length > 0 && (
              <span className="max-sm:block">
                <span className="max-sm:hidden"> · </span>
                {/* Each in one piece with the dot after it, so a line never starts with one. The last is what it does now, or did. */}
                {times.map((t, i) => <Fragment key={i}><span className="inline-block last:text-fg-2">{t}{i < times.length - 1 && "\u00a0·"}</span>{" "}</Fragment>)}
              </span>
            )}
          </span>
        </div>
        <div className="font-mono text-[12px] text-fg-2 sm:truncate max-sm:[overflow-wrap:anywhere]" title={j.command}>{j.command}</div>
        {paused && <div className="text-[12.5px] text-fg-3 [overflow-wrap:anywhere]">Waits for {j.only}, which is paused</div>}
      </div>
      {j.state === "waiting" && <MoveJob job={j} jobs={jobs} open={moving} onOpen={onMoving} onError={onError} onMoved={onChanged} />}
      {mac && <Chip className="max-w-44 max-sm:hidden"><span className="truncate" title={mac}>{mac}</span></Chip>}
      {live ? (
        <button
          type="button"
          className={cx("btn-ghost hit-44 shrink-0 max-sm:h-11", FOCUS, cancel.busy && "animate-breathe disabled:opacity-100")}
          aria-label={`Cancel ${j.agent_name}'s ${jobTerm(j)}`}
          aria-busy={cancel.busy}
          disabled={cancel.busy}
          onClick={() => (j.state === "running" ? setAsking(true) : void stop())}
        >
          Cancel
        </button>
      ) : (
        <Result job={j} />
      )}
      {asking && (
        <CancelDialog job={j} now={now} pending={cancel.busy} onConfirm={stop} onClose={() => setAsking(false)} />
      )}
    </li>
  );
}

function Result({ job }: { job: HeavyJob }) {
  return <StateChip {...jobResult(job)} />;
}

/** The agent's sticker, which opens it; a plain disc once the agent was deleted. */
function AgentFace({ id, name }: { id: string; name: string }) {
  const a = useAgents().items?.find((a) => a.id === id);
  if (!a) return <span className="size-6 shrink-0 rounded-full bg-ink-700" />;
  return (
    <Link to={`/agents/${encodeURIComponent(id)}`} className={cx("hit-44 shrink-0 rounded-full", FOCUS)} aria-label={`Open ${name}`}>
      <Sticker avatar={a.avatar} lead={a.role === "lead"} shared={!!a.shared_by} size={24} />
    </Link>
  );
}

/** Asks before a helper computer is removed: what goes from it, what stays, and the line to clean it up by hand. */
function RemoveDialog({ mac, line, onRemoved, onClose }: { mac: HelperMac; line: string; onRemoved: () => void; onClose: () => void }) {
  const remove = useAction();
  const title = `Remove ${mac.name}?`;
  const confirm = () =>
    remove.run(async () => {
      await api.removeHelper(mac.id);
      toast(`${mac.name} was removed.`);
      onRemoved();
      onClose();
    });
  return (
    <Dialog title={title} onClose={onClose} size="lg" className="space-y-3 p-5">
      <h3 className="text-[16px] font-medium tracking-[-0.01em] [overflow-wrap:anywhere]">{title}</h3>
      <p className="text-[13px] text-fg-2">
        It stops being a {helperTerm(mac.system)} at once. {mac.state === "offline" ? "It is offline, so it cleans itself up when it next connects." : "Its running job goes back to the queue, or fails if it may run only there."}
      </p>
      <p className="text-[13px] text-fg-2">
        {mac.system === "windows" ? (
          <>
            <strong className="font-medium text-fg">Deleted from that PC:</strong> Loft's own Linux with all that is in it, also the programs agents installed there, such as Blender.
            <br />
            <strong className="font-medium text-fg">Stays:</strong> your Windows files and any other Linux you have there.
          </>
        ) : (
          <>
            <strong className="font-medium text-fg">Deleted from that {mac.system === "mac" ? "Mac" : "computer"}:</strong> Loft's helper, its key, its background service and the agents' workspaces there.
            <br />
            <strong className="font-medium text-fg">Stays:</strong> the programs agents installed there, such as Blender.
          </>
        )}
      </p>
      <p className="text-[13px] text-fg-2">To clean it up yourself, paste this in {WHERE[mac.system]}:</p>
      <CodeBlock code={line} whole />
      <ErrorLine error={remove.error} />
      <div className="flex justify-end gap-2 pt-1.5">
        <button type="button" className={cx("btn-ghost max-sm:h-11", FOCUS)} onClick={onClose}>Cancel</button>
        <button type="button" className={cx("btn text-bad max-sm:h-11", FOCUS, remove.busy && "animate-breathe")} aria-busy={remove.busy} onClick={() => void confirm()}>Remove</button>
      </div>
    </Dialog>
  );
}

/** Where the line that cleans a computer up is pasted. */
const WHERE = { mac: "that Mac's Terminal", linux: "that computer's terminal", windows: "that PC's PowerShell" };

function CancelDialog({ job, now, pending, onConfirm, onClose }: { job: HeavyJob; now: number; pending: boolean; onConfirm: () => void; onClose: () => void }) {
  const title = `Cancel this ${jobTerm(job)}?`;
  const ready = !job.helper || !!job.ran_at;
  const since = fmtSpan((now - Date.parse((job.ran_at ?? job.started_at)!)) / 1000);
  return (
    <Dialog title={title} onClose={onClose} size="lg" className="space-y-3 p-5">
      <h3 className="text-[16px] font-medium tracking-[-0.01em]">{title}</h3>
      <p className="text-[13px] text-fg-2">{job.agent_name}'s {job.quick ? "command" : "job"} has {ready ? "run" : "been getting ready"} for {since} on {job.mac}. It stops now, and its work so far is lost.</p>
      <code className="block whitespace-pre-wrap rounded-xl border border-line bg-ink-950 p-3 font-mono text-[12.5px] leading-[1.6] text-fg [overflow-wrap:anywhere]">{job.command}</code>
      <div className="flex justify-end gap-2 pt-1.5">
        <button type="button" className={cx("btn-ghost max-sm:h-11", FOCUS)} onClick={onClose}>Keep running</button>
        <button type="button" className={cx("btn text-bad max-sm:h-11", FOCUS, pending && "animate-breathe disabled:opacity-100")} disabled={pending} aria-busy={pending} onClick={onConfirm}>{job.quick ? "Cancel command" : "Cancel job"}</button>
      </div>
    </Dialog>
  );
}
