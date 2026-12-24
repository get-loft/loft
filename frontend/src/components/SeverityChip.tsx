import { cx } from "../lib/format";
import { severityWord, type Severity } from "../lib/followUps";

// DESIGN.md `severity-chip`: high in {colors.bad}, medium in {colors.warn}, each with a 45% border; low neutral.
const TONE: Record<Severity, { chip: string; dot: string }> = {
  high: { chip: "text-bad border-bad/45", dot: "bg-bad" },
  medium: { chip: "text-warn border-warn/45", dot: "bg-warn" },
  low: { chip: "text-fg-2 border-line-strong", dot: "bg-fg-3" },
};

/** A Follow-up's severity: a mono pill with a 6px dot and the word, never the colour alone. */
export function SeverityChip({ value, className }: { value: Severity; className?: string }) {
  const t = TONE[value];
  return (
    <span data-severity={value} title="Severity" className={cx("inline-flex shrink-0 items-center gap-[5px] whitespace-nowrap rounded-full border px-[7px] font-mono text-[11px] leading-[17px]", t.chip, className)}>
      <span className={cx("size-1.5 rounded-full", t.dot)} aria-hidden />
      {severityWord(value)}
    </span>
  );
}

/** The colour of the active item's word in the severity control: high and medium in theirs, low as any active item. */
export const severityText = (s: Severity): string => (s === "low" ? "text-fg" : TONE[s].chip.split(" ")[0]);
