import { Fragment } from "react";
import type { IssueDelivery } from "../lib/api";
import { cx } from "../lib/format";
import { measuresLine } from "../lib/measures";
import { useNow } from "../lib/useNow";

/** A Delivery's measures line on its cards and its spec's page: its time, Change rounds and Actions minutes, the
 *  numbers in mono. While it runs the time moves every 30 s, like the Waiting for CI clock. Nothing for a Delivery
 *  with no measures. */
export function MeasuresLine({ d, className }: { d: Pick<IssueDelivery, "started" | "measures" | "actions_minutes" | "actions_weighted"> | null | undefined; className?: string }) {
  const now = useNow(30_000, !!d?.measures?.live);
  const line = measuresLine(d, now);
  if (!line) return null;
  return (
    <div className={cx("flex min-w-0 flex-wrap items-baseline gap-x-1.5 text-[12.5px] text-fg-3", className)} data-delivery-measures>
      {line.parts.map((p, i) => (
        <Fragment key={i}>
          {i > 0 && <span aria-hidden>·</span>}
          <span title={p.title}>
            {p.before}
            <span className="font-mono text-[12px] text-fg-2 tabular-nums">{p.num}</span>
            {p.after}
          </span>
        </Fragment>
      ))}
    </div>
  );
}
