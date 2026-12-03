import { useId } from "react";
import { cx } from "../lib/format";
import { HelpHint } from "./HelpHint";

/** A switch with its label and one short hint. `help` is the long version, behind a (?) next to the label (outside the
 * <label>, which names only the switch); `end` puts the switch on the right, as in a Settings row. */
export function Toggle({ on, onChange, label, hint, help, end }: { on: boolean; onChange: (v: boolean) => void; label: string; hint?: string; help?: string; end?: boolean }) {
  const id = useId();
  const button = (
    <button id={id} type="button" role="switch" aria-checked={on} onClick={() => onChange(!on)} className={cx("mt-0.5 flex h-5 w-9 shrink-0 items-center rounded-full p-0.5 transition-colors", on ? "bg-accent" : "bg-ink-700")}>
      <span className={cx("size-4 rounded-full bg-ink-950 transition-transform", on && "translate-x-4")} />
    </button>
  );
  return (
    <div className="relative flex w-full items-start gap-3">
      {!end && button}
      <div className="min-w-0 flex-1">
        <div className="flex items-center gap-2">
          <label htmlFor={id} className="cursor-pointer text-[13.5px] text-fg">{label}</label>
          {help && <HelpHint label={label}>{help}</HelpHint>}
        </div>
        {hint && <span className="block text-[11.5px] text-fg-3">{hint}</span>}
      </div>
      {end && button}
    </div>
  );
}
