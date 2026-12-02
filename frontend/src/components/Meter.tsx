import { cx } from "../lib/format";

/** A thin bar filled to `pct` (0–100) in `tone`, a background class such as `usageTone`'s. */
export function Meter({ pct, tone }: { pct: number; tone: string }) {
  return (
    <div className="h-1.5 overflow-hidden rounded-full bg-ink-700">
      <div className={cx("h-full rounded-full", tone)} style={{ width: `${Math.max(0, Math.min(100, pct))}%` }} />
    </div>
  );
}
