import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { Check, ChevronDown } from "lucide-react";
import { api } from "../lib/api";
import { cx } from "../lib/format";
import { mayRunOn, moveNote, sentence, type HeavyJob, type HeavyJobsView, type HelperMac, type Move } from "../lib/heavyJobs";
import { errorText, useAction } from "../lib/useAction";
import { ConfirmDialog } from "../components/Dialog";

const ROW = "flex w-full items-center gap-3 rounded-xl px-2.5 py-1.5 text-left hover:bg-white/5 focus-visible:bg-white/[0.08] focus-visible:outline-none aria-disabled:cursor-default aria-disabled:hover:bg-transparent max-md:min-h-11";

/** Where a job that waits may run: a button with a menu of the computers the user can move it to. `open`: its menu or its question
 *  shows, which the list keeps, to say so when the job stops waiting meanwhile. */
export function MoveJob({ job: j, jobs, open, onOpen, onError, onMoved }: { job: HeavyJob; jobs: HeavyJobsView; open: boolean; onOpen: (open: boolean) => void; onError: (why: string | null) => void; onMoved: () => void }) {
  // The Linux computer or Windows PC chosen, until the user confirms it.
  const [asking, setAsking] = useState<HelperMac | null>(null);
  // Up when there is more room over the button, and no higher than that room.
  const [at, setAt] = useState({ up: false, maxHeight: 400 });
  const move = useAction();
  const box = useRef<HTMLDivElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const btn = useRef<HTMLButtonElement>(null);
  const moves = j.moves ?? [];
  const shown = open && !asking;

  const close = () => {
    onOpen(false);
    btn.current?.focus();
  };
  const toggle = () => {
    if (open) return close();
    const r = btn.current!.getBoundingClientRect();
    const [over, under] = [r.top - 80, window.innerHeight - r.bottom - 24];
    setAt({ up: under < 320 && over > under, maxHeight: Math.max(160, Math.max(over, under)) });
    onError(null);
    onOpen(true);
  };
  useEffect(() => {
    if (!shown) return;
    // Not scrolled to, so the menu opens at its top, with what a move means.
    (menu.current?.querySelector<HTMLElement>("[aria-checked=true]") ?? menu.current?.querySelector<HTMLElement>("button"))?.focus({ preventScroll: true });
    const outside = (e: MouseEvent) => !box.current?.contains(e.target as Node) && onOpen(false);
    document.addEventListener("mousedown", outside);
    return () => document.removeEventListener("mousedown", outside);
    // Only as it opens: the page renders every second.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [shown]);

  const go = (to: string) =>
    move.run(async () => {
      setAsking(null);
      close();
      try {
        await api.moveHeavyJob(j.id, to);
      } catch (e) {
        onError(`Couldn't move ${j.agent_name}'s heavy job. ${errorText(e)}`);
      }
      onMoved();
    });
  const choose = (m: Move) => {
    if (m.no) return;
    if (m.to === j.to) return close();
    const helper = jobs.helpers.find((h) => h.id === m.to);
    // Its agent may count on a Mac.
    if (helper && helper.system !== "mac" && !m.asked && !moves.some((o) => o.to === "any")) setAsking(helper);
    else void go(m.to);
  };
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Escape" || e.key === "Tab") {
      e.preventDefault();
      return close();
    }
    const rows = [...menu.current!.querySelectorAll<HTMLElement>("button")];
    const row = rows.indexOf(document.activeElement as HTMLElement);
    const next = { ArrowDown: (row + 1) % rows.length, ArrowUp: row <= 0 ? rows.length - 1 : row - 1, Home: 0, End: rows.length - 1 }[e.key];
    if (next === undefined) return;
    e.preventDefault();
    rows[next].focus();
  };
  const where = mayRunOn(j);
  return (
    <div ref={box} className="relative min-w-0 shrink-0 max-sm:order-last max-sm:basis-full max-sm:pl-[60px]">
      <button
        ref={btn}
        type="button"
        aria-haspopup="menu"
        aria-expanded={shown}
        aria-label={`${where}: move ${j.agent_name}'s heavy job`}
        aria-busy={move.busy}
        title={where}
        onClick={toggle}
        className={cx("chip max-w-44 bg-ink-800 hover:text-fg focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-accent max-sm:min-h-11 max-sm:max-w-full max-sm:px-3.5 max-sm:text-[12px]", move.busy && "animate-breathe")}
      >
        <span className="truncate">{where}</span>
        <ChevronDown aria-hidden className={cx("size-3 shrink-0 text-fg-3 transition-transform motion-reduce:transition-none", shown && "rotate-180")} />
      </button>
      {shown && (
        <div
          ref={menu}
          role="menu"
          aria-label={`Move ${j.agent_name}'s heavy job`}
          tabIndex={-1}
          onKeyDown={onKeyDown}
          style={{ maxHeight: at.maxHeight }}
          className={cx("absolute right-0 z-40 w-80 overflow-y-auto overscroll-contain rounded-2xl border border-line-strong bg-ink-800 p-2 shadow-xl outline-none max-sm:left-0 max-sm:w-auto", at.up ? "bottom-full mb-2" : "top-full mt-2")}
        >
          <p className="px-2.5 pb-2 pt-1 text-[12px] leading-snug text-fg-3 [overflow-wrap:anywhere]">
            The job keeps its turn, and {j.agent_name} is told. Times and results may differ on another computer. On one that lacks a program it needs, it fails.
          </p>
          {moves.map((m) => (
            <button key={m.to} type="button" role="menuitemradio" aria-checked={m.to === j.to} aria-disabled={!!m.no || undefined} tabIndex={-1} onClick={() => choose(m)} className={ROW}>
              <span className="min-w-0 flex-1 [overflow-wrap:anywhere]">
                <span className={cx("block text-[13.5px]", m.no ? "text-fg-3" : "text-fg")}>{sentence(m.name)}</span>
                <span className="block text-[12px] leading-snug text-fg-3">{moveNote(m, jobs)}{m.asked && ` · ${j.agent_name}'s choice`}</span>
              </span>
              {m.to === j.to && <Check aria-hidden className="size-4 shrink-0 text-accent" />}
            </button>
          ))}
        </div>
      )}
      {asking && (
        <ConfirmDialog
          title={`Move it to ${asking.name}?`}
          body={
            <>
              <p>{asking.name} is a {asking.system === "windows" ? "Windows PC, where jobs run on Linux" : "Linux computer"}. {j.agent_name} didn't say this job may run there.</p>
              <ul className="mt-2 list-disc space-y-1 pl-4">
                <li>The job's programs must be there, or it fails.</li>
                <li>Its results may differ from a Mac's.</li>
                <li>What it brings back replaces {j.agent_name}'s files.</li>
              </ul>
            </>
          }
          confirmLabel="Move job"
          cancelLabel="Back"
          onConfirm={() => void go(asking.id)}
          onClose={() => setAsking(null)}
        />
      )}
    </div>
  );
}
