import { ArrowRight } from "lucide-react";
import { cx } from "../lib/format";

/** "from → into": a branch and the one it merges into, in mono. `wrap` lets a long name break, so it's never cut. */
export function Branches({ from, into, wrap, className }: { from: string; into: string; wrap?: boolean; className?: string }) {
  const name = cx("rounded bg-white/[0.05] px-1.5 py-px text-fg-2", wrap && "[overflow-wrap:anywhere]");
  return (
    <span className={cx("flex items-center gap-1", wrap && "min-w-0 flex-wrap", className)}>
      <span className={name}>{from}</span>
      {/* The arrow goes to the next line with the branch it points to. */}
      <span className={cx("flex items-center gap-1", wrap && "min-w-0")}>
        <ArrowRight className="size-3 shrink-0" aria-hidden />
        <span className="sr-only">into</span>
        <span className={name}>{into}</span>
      </span>
    </span>
  );
}
