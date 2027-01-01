import { useCallback, useEffect, useRef, useState } from "react";
import { Link } from "react-router";
import { api } from "../lib/api";
import { cx } from "../lib/format";
import { helperTerm, SYSTEMS, systemName, type HeavyJobsView, type HelperAsk, type System } from "../lib/heavyJobs";
import { settingsHref } from "../lib/settingsPages";
import { errorText, useAction } from "../lib/useAction";
import { Callout, ErrorLine } from "../components/Callout";
import { Dialog } from "../components/Dialog";
import { toast } from "../components/FloatingBar";
import { ElasticPill } from "../components/ElasticPill";
import { ExpiresIn } from "../components/HelperCode";
import { Chip } from "../components/StateChip";
import { CodeBlock } from "./agents/Components";

const FOCUS = "focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-accent";
const GHOST = cx("btn-ghost max-sm:h-11", FOCUS);
const PRIMARY = cx("btn-primary max-sm:h-11", FOCUS);

/** What the dialog says for each kind of computer: what it is, where its line is pasted, what comes then, and the kind of access Allow gives. */
const KIND: Record<System, { about: string; paste: string; then: string; that: string; check: string; access: string }> = {
  mac: {
    about: "Another Mac of yours, with the same kind of processor as this one. It needs Tailscale, signed in to your account.",
    paste: "On that Mac, open Terminal and paste this line:",
    then: "It shows a 6-digit code.",
    that: "that Mac",
    check: "the Terminal on that Mac",
    access: "Heavy jobs run there as you, with your full access on that Mac.",
  },
  windows: {
    about: "A PC of yours with Windows 10 or 11 and an Intel or AMD processor. It needs WSL, and Tailscale signed in to your account. That PC gets the jobs that may run on any computer. This Mac needs rustup, to build Loft's helper for it.",
    paste: "On that PC, open PowerShell as yourself and paste this line:",
    then: "It downloads a Linux of Loft's own, about 400 MB, then shows a 6-digit code.",
    that: "that PC",
    check: "PowerShell on that PC",
    access: "Heavy jobs run there in a Linux of Loft's own, apart from your Windows files.",
  },
  linux: {
    about: "A Linux computer of yours with systemd and an Intel or AMD processor. It needs Tailscale, signed in to your account. It gets the jobs that may run on any computer. This Mac needs rustup, to build Loft's helper for it.",
    paste: "On that computer, open a terminal as yourself, not as root, and paste this line:",
    then: "It shows a 6-digit code.",
    that: "that computer",
    check: "the terminal on that computer",
    access: "Heavy jobs run there as you, with your full access on that computer.",
  },
};

/** Add a computer: its kind and the line to paste on it, then its code with Allow and Deny once it asks. */
export function AddHelperMac({ jobs, onChanged, onClose }: { jobs: HeavyJobsView; onChanged: () => void; onClose: () => void }) {
  // The computer shown stays until its request ends, so another that asks meanwhile never takes its place under the pointer.
  const [system, setSystem] = useState<System>("mac");
  const [shown, setShown] = useState<string | null>(null);
  const [expired, setExpired] = useState<string | null>(null);
  const ask = jobs.asks.find((a) => (shown ? a.id === shown : a.state === "waiting"));
  const close = useRef(onClose);
  close.current = onClose;
  useEffect(() => {
    if (ask?.state === "waiting") {
      setShown(ask.id);
      setExpired(null);
      return;
    }
    if (!shown) return;
    // Answered here or in Needs you, or nobody answered in time.
    setShown(null);
    if (ask?.state === "allowed") toast(`${ask.name} is now a ${helperTerm(ask.system)}.`);
    if (ask?.state === "allowed" || ask?.state === "denied") close.current();
    if (ask?.state === "expired") setExpired(ask.name);
  }, [ask?.id, ask?.state, ask?.name, ask?.system, shown]);
  const asks = ask?.state === "waiting";
  const title = asks ? `${ask.name} asks to be a ${helperTerm(ask.system)}` : "Add a computer";
  return (
    <Dialog title={title} onClose={onClose} size="lg" className="space-y-3 p-5">
      <h3 className="text-[16px] font-medium tracking-[-0.01em] [overflow-wrap:anywhere]">{title}</h3>
      {asks ? <Compare key={ask.id} ask={ask} onAnswered={onChanged} /> : <Paste system={system} onSystem={setSystem} expired={expired} onClose={onClose} />}
    </Dialog>
  );
}

/** Step 1: which kind of computer it is and the line to paste there, or how to give Loft the address it needs. */
function Paste({ system, onSystem, expired, onClose }: { system: System; onSystem: (s: System) => void; expired: string | null; onClose: () => void }) {
  const [lines, setLines] = useState<{ line: string | null; windows: string | null } | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const load = useCallback(() => {
    setFailed(null);
    api.helperLine().then(setLines, (e) => setFailed(errorText(e)));
  }, []);
  useEffect(load, [load]);
  if (lines && !lines.line)
    return (
      <>
        <p className="text-[13px] text-fg-2">Your other computers reach this Loft through its Tailscale https address, and it has none yet.</p>
        <p className="text-[13px] text-fg-2">Turn it on in Settings › Other devices, then come back here.</p>
        <div className="flex justify-end gap-2 pt-1.5">
          <button type="button" className={GHOST} onClick={onClose}>Close</button>
          <Link to={`${settingsHref("devices")}#https`} className={PRIMARY}>Open Other devices</Link>
        </div>
      </>
    );
  const kind = KIND[system];
  const line = system === "windows" ? lines?.windows : lines?.line;
  return (
    <>
      <div className="flex flex-wrap items-center gap-x-4 gap-y-1.5">
        <span id="computer-kind" className="text-[13px] text-fg-2">Which kind of computer is it?</span>
        <div role="group" aria-labelledby="computer-kind" className="relative inline-flex items-center rounded-full border border-line bg-ink-900 p-0.5">
          <ElasticPill className="inset-y-0.5 bg-white/10" />
          {SYSTEMS.map(([s, name]) => (
            <button key={s} type="button" data-tab aria-pressed={s === system} onClick={() => onSystem(s)} className={cx("relative rounded-full px-3 py-1 text-[13px] transition-colors max-sm:h-11", FOCUS, s === system ? "text-fg" : "text-fg-3 hover:text-fg")}>
              {name}
            </button>
          ))}
        </div>
      </div>
      <p className="text-[13px] text-fg-2">{kind.about}</p>
      <ol className="list-decimal space-y-3 pl-[18px] text-[13px] text-fg-2">
        <li>
          <span>{kind.paste}</span>
          <div className="mt-2">
            {line ? <CodeBlock code={line} whole /> : failed ? <ErrorLine error={`Couldn't read the line: ${failed}`} onRetry={load} /> : <div className="skeleton h-20 rounded-xl" aria-busy="true" aria-label="Loading the line" />}
          </div>
        </li>
        <li>{kind.then} The same code appears here, for you to compare.</li>
      </ol>
      {expired && <Callout tone="warn">{expired}'s code expired before you answered. Run the line there again for a new one.</Callout>}
      <div className="flex items-center gap-2 font-mono text-[12px] text-fg-2">
        <span className="inline-block shrink-0 text-[15px] leading-none text-accent motion-safe:animate-star" aria-hidden="true">✻</span>
        <span role="status">Waiting for {kind.that}…</span>
      </div>
      <div className="flex justify-end pt-1.5">
        <button type="button" className={GHOST} onClick={onClose}>Close</button>
      </div>
    </>
  );
}

/** Step 2: the code to compare with the one that computer shows, and its kind beside it. The dialog moves on once the server says it ended. */
function Compare({ ask, onAnswered }: { ask: HelperAsk; onAnswered: () => void }) {
  const [allow, setAllow] = useState(false);
  const act = useAction();
  const kind = KIND[ask.system];
  const answer = (yes: boolean) => {
    setAllow(yes);
    void act.run(async () => {
      await api.answerHelper(ask.id, yes);
      onAnswered();
    });
  };
  const pending = (yes: boolean) => act.busy && allow === yes && "animate-breathe disabled:opacity-100";
  return (
    <>
      <p className="text-[13px] text-fg-2">Check that {kind.check} shows this code. Allow only if it is the same.</p>
      <div className="flex flex-wrap items-center justify-center gap-x-4 gap-y-1 rounded-xl border border-line bg-ink-900 p-4">
        <div role="group" aria-label="Code" className="font-mono text-[30px] leading-normal tracking-[0.12em] text-fg tabular-nums">{ask.code}</div>
        <Chip className="font-normal">{systemName(ask.system)}</Chip>
      </div>
      <p className="font-mono text-[11px] text-fg-3 tabular-nums first-letter:uppercase"><ExpiresIn left={ask.expires_in ?? 0} read={ask} /></p>
      <p className="text-[13px] text-fg-2">{kind.access}</p>
      <ErrorLine error={act.error} />
      <div className="flex justify-end gap-2 pt-1.5">
        <button type="button" className={cx(GHOST, pending(false))} disabled={act.busy} aria-busy={act.busy && !allow} onClick={() => answer(false)}>Deny</button>
        <button type="button" className={cx(PRIMARY, pending(true))} disabled={act.busy} aria-busy={act.busy && allow} onClick={() => answer(true)}>Allow</button>
      </div>
    </>
  );
}
