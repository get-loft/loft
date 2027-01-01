import { useMemo } from "react";
import { fmtDuration } from "../lib/time";
import { useNow } from "../lib/useNow";

/** "Expires in 1m 42s", counting down from `left` seconds, as `read` (what the server last said) had it. */
export function ExpiresIn({ left, read }: { left: number; read: unknown }) {
  // By this device's clock from when it was read: the server's may differ.
  const until = useMemo(() => Date.now() + left * 1000, [left, read]);
  const now = useNow(1000);
  return <>expires in {fmtDuration(until - now)}</>;
}

/** The code a computer that asks to be a helper shows, in Needs you: large, to compare, with the time it has left. */
export function HelperCode({ code, left, read }: { code: string; left: number; read: unknown }) {
  return (
    <div role="group" aria-label="Code" className="flex flex-wrap items-baseline gap-x-3 rounded-xl border border-line bg-ink-900 px-3.5 py-2.5 font-mono text-[24px] tracking-[0.12em] text-fg tabular-nums">
      {code}
      <span className="text-[11px] tracking-normal text-fg-3"><ExpiresIn left={left} read={read} /></span>
    </div>
  );
}
