import { useEffect, useRef, useState } from "react";
import { cx } from "../lib/format";
import { parseSlots } from "../lib/loftCi";

/** How many of something go at once: saved on Enter or on leaving the field. One refused (not a whole number from 1 to
 *  `max`) says `refused` and goes back to the number saved. `name`: what it is called when its `label` isn't enough. */
export function SlotsField({ value, max = Infinity, label, name, refused, busy, invalid, className, onChoose, onRefuse }: {
  value: number;
  max?: number;
  label: string;
  name?: string;
  refused: string;
  busy: boolean;
  invalid: boolean;
  className?: string;
  onChoose: (n: number) => Promise<unknown>;
  onRefuse: (why: string | null) => void;
}) {
  const [draft, setDraft] = useState(String(value));
  const typed = useRef(false);
  useEffect(() => {
    if (!typed.current) setDraft(String(value));
  }, [value]);
  const commit = async () => {
    // Nothing typed since the last one: leaving the field after Enter keeps what it said.
    if (busy || !typed.current) return;
    typed.current = false;
    const n = parseSlots(draft);
    if (n === null || n > max) onRefuse(refused);
    else if (n !== value && (await onChoose(n))) return;
    setDraft(String(value));
  };
  return (
    <label className="flex shrink-0 items-center gap-2.5 text-[12.5px] text-fg-2">
      <input
        className={cx("input w-16 px-2 py-1.5 text-center font-mono text-[12.5px] tabular-nums max-sm:h-11", className)}
        type="number"
        min={1}
        max={Number.isFinite(max) ? max : undefined}
        step={1}
        value={draft}
        readOnly={busy}
        aria-label={name}
        aria-invalid={invalid}
        aria-busy={busy}
        onChange={(e) => {
          typed.current = true;
          onRefuse(null);
          setDraft(e.target.value);
        }}
        onBlur={commit}
        onKeyDown={(e) => e.key === "Enter" && commit()}
      />
      {label}
    </label>
  );
}
