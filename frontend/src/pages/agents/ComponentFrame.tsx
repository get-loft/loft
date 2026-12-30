import type { HTMLAttributes } from "react";
import { cx } from "../../lib/format";

/** The component-frame (DESIGN.md) every framed Component draws in. `className` replaces the default overflow-hidden. */
export function ComponentFrame({ className = "overflow-hidden", ...rest }: HTMLAttributes<HTMLDivElement>) {
  return <div className={cx("rounded-2xl border border-line-strong bg-ink-900/80", className)} {...rest} />;
}
