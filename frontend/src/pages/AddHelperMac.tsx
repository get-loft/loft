import { useCallback, useEffect, useRef, useState } from "react";
import { Link } from "react-router";
import { api } from "../lib/api";
import { cx } from "../lib/format";
import type { HeavyJobsView, HelperAsk } from "../lib/heavyJobs";
import { settingsHref } from "../lib/settingsPages";
import { errorText, useAction } from "../lib/useAction";
import { Callout, ErrorLine } from "../components/Callout";
import { Dialog } from "../components/Dialog";
import { toast } from "../components/FloatingBar";
import { ExpiresIn } from "../components/HelperCode";
import { CodeBlock } from "./agents/Components";

const FOCUS = "focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-accent";
const GHOST = cx("btn-ghost max-sm:h-11", FOCUS);
const PRIMARY = cx("btn-primary max-sm:h-11", FOCUS);

/** Add a Helper Mac: the line to paste on that Mac, then its code with Allow and Deny once it asks. */
export function AddHelperMac({ jobs, onChanged, onClose }: { jobs: HeavyJobsView; onChanged: () => void; onClose: () => void }) {
  // The Mac shown stays until its request ends, so another that asks meanwhile never takes its place under the pointer.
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
    if (ask?.state === "allowed") toast(`${ask.name} is now a Helper Mac.`);
    if (ask?.state === "allowed" || ask?.state === "denied") close.current();
    if (ask?.state === "expired") setExpired(ask.name);
  }, [ask?.id, ask?.state, ask?.name, shown]);
  const asks = ask?.state === "waiting";
  const title = asks ? `${ask.name} asks to be a Helper Mac` : "Add a Helper Mac";
  return (
    <Dialog title={title} onClose={onClose} size="lg" className="space-y-3 p-5">
      <h3 className="text-[16px] font-medium tracking-[-0.01em] [overflow-wrap:anywhere]">{title}</h3>
      {asks ? <Compare key={ask.id} ask={ask} onAnswered={onChanged} /> : <Paste expired={expired} onClose={onClose} />}
    </Dialog>
  );
}

/** Step 1: the line to paste, or how to give Loft the address it needs. */
function Paste({ expired, onClose }: { expired: string | null; onClose: () => void }) {
  const [line, setLine] = useState<string | null | undefined>();
  const [failed, setFailed] = useState<string | null>(null);
  const load = useCallback(() => {
    setFailed(null);
    api.helperLine().then((r) => setLine(r.line), (e) => setFailed(errorText(e)));
  }, []);
  useEffect(load, [load]);
  if (line === null)
    return (
      <>
        <p className="text-[13px] text-fg-2">A Helper Mac reaches this Loft through its Tailscale https address, and this Loft has none yet.</p>
        <p className="text-[13px] text-fg-2">Turn it on in Settings › Other devices, then come back here.</p>
        <div className="flex justify-end gap-2 pt-1.5">
          <button type="button" className={GHOST} onClick={onClose}>Close</button>
          <Link to={`${settingsHref("devices")}#https`} className={PRIMARY}>Open Other devices</Link>
        </div>
      </>
    );
  return (
    <>
      <p className="text-[13px] text-fg-2">Another Mac of yours that runs heavy jobs for this Loft. It needs Tailscale, signed in to your account.</p>
      <ol className="list-decimal space-y-3 pl-[18px] text-[13px] text-fg-2">
        <li>
          <span>On that Mac, open Terminal and paste this line:</span>
          <div className="mt-2">
            {line ? <CodeBlock code={line} whole /> : failed ? <ErrorLine error={`Couldn't read the line: ${failed}`} onRetry={load} /> : <div className="skeleton h-20 rounded-xl" aria-busy="true" aria-label="Loading the line" />}
          </div>
        </li>
        <li>It shows a 6-digit code. The same code appears here, for you to compare.</li>
      </ol>
      {expired && <Callout tone="warn">{expired}'s code expired before you answered. Run the line there again for a new one.</Callout>}
      <div className="flex items-center gap-2 font-mono text-[12px] text-fg-2">
        <span className="inline-block shrink-0 text-[15px] leading-none text-accent motion-safe:animate-star" aria-hidden="true">✻</span>
        <span role="status">Waiting for that Mac…</span>
      </div>
      <div className="flex justify-end pt-1.5">
        <button type="button" className={GHOST} onClick={onClose}>Close</button>
      </div>
    </>
  );
}

/** Step 2: the code to compare with the one in that Mac's Terminal. The dialog moves on once the server says it ended. */
function Compare({ ask, onAnswered }: { ask: HelperAsk; onAnswered: () => void }) {
  const [allow, setAllow] = useState(false);
  const act = useAction();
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
      <p className="text-[13px] text-fg-2">Check that the Terminal on that Mac shows this code. Allow only if it is the same.</p>
      <div role="group" aria-label="Code" className="rounded-xl border border-line bg-ink-900 p-4 text-center font-mono text-[30px] leading-normal tracking-[0.12em] text-fg tabular-nums">{ask.code}</div>
      <p className="font-mono text-[11px] text-fg-3 tabular-nums first-letter:uppercase"><ExpiresIn left={ask.expires_in ?? 0} read={ask} /></p>
      <p className="text-[13px] text-fg-2">Heavy jobs run there as you, with your full access on that Mac.</p>
      <ErrorLine error={act.error} />
      <div className="flex justify-end gap-2 pt-1.5">
        <button type="button" className={cx(GHOST, pending(false))} disabled={act.busy} aria-busy={act.busy && !allow} onClick={() => answer(false)}>Deny</button>
        <button type="button" className={cx(PRIMARY, pending(true))} disabled={act.busy} aria-busy={act.busy && allow} onClick={() => answer(true)}>Allow</button>
      </div>
    </>
  );
}
