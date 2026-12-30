import type { ReactNode } from "react";
import { cx } from "../lib/format";

export const Chip = ({ className, children }: { className?: string; children: ReactNode }) => <span className={cx("chip shrink-0", className)}>{children}</span>;

/** A state in a chip: a dot and its word. */
export const StateChip = ({ word, text, dot }: { word: string; text: string; dot: string }) => (
  <Chip className={cx("font-normal", text)}><span className={cx("size-1.5 rounded-full", dot)} aria-hidden />{word}</Chip>
);
