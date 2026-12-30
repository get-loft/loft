import { useEffect, useId, useState, type ReactNode } from "react";
import { cx } from "../lib/format";
import { errorText } from "../lib/useAction";
import { PRIORITIES, priorityChip, priorityChoice, priorityLabelLine, type Priority } from "../lib/priority";
import { ElasticPill } from "./ElasticPill";
import { ErrorLine } from "./Callout";

/** A ticket's or a spec's Priority row: a `segmented` High / Normal / Low that saves on click. The new value shows at once and
 *  its pill breathes until `save` answers; a failure puts the old one back and says why. On GitHub, the label it sets is named under it. */
export function PriorityControl({ value, github, save }: { value: Priority; github: boolean; save: (p: Priority) => Promise<unknown> }) {
  return (
    <SavedSegmented
      label="Priority"
      what="priority"
      options={PRIORITIES}
      value={priorityChoice(value)}
      save={save}
      footer={github ? (p) => <div className="font-mono text-[11px] text-fg-3">{priorityLabelLine(p)}</div> : undefined}
    />
  );
}

/** A labelled `segmented` control that saves on click (a Priority, a Follow-up's severity): the new value shows at once and
 *  its pill breathes until `save` answers; a failure puts the old one back and says "Couldn't save the <what>: …".
 *  `tone`: the active item's word colour by value; `rowClassName`: the label and control's row (on a phone, one at each end);
 *  `className`: the whole, with its footer and error. */
export function SavedSegmented<T extends string>({ label, what, options, value, save, tone, footer, rowClassName, className }: {
  label: string; what: string; options: readonly (readonly [T, string])[]; value: T; save: (v: T) => Promise<unknown>; tone?: (v: T) => string; footer?: (v: T) => ReactNode; rowClassName?: string; className?: string;
}) {
  const [shown, setShown] = useState<T>(value);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const labelId = useId();
  // The issue changed (the save's own answer, another device, GitHub): show it.
  useEffect(() => setShown(value), [value]);

  const pick = async (v: T) => {
    if (pending || v === shown) return;
    const was = shown;
    setShown(v);
    setPending(true);
    setError(null);
    try {
      await save(v);
    } catch (e) {
      setShown(was);
      setError(`Couldn't save the ${what}: ${errorText(e).replace(/\.$/, "")}.`);
    } finally {
      setPending(false);
    }
  };

  return (
    <div className={cx("space-y-1.5", className)}>
      <div className={cx("flex flex-wrap items-center gap-x-4 gap-y-1.5", rowClassName)}>
        <span className="text-[13px] text-fg-2" id={labelId}>{label}</span>
        <div role="group" aria-labelledby={labelId} aria-busy={pending} className="relative inline-flex items-center rounded-full border border-line bg-ink-900 p-0.5">
          <ElasticPill className={cx("inset-y-0.5 bg-white/10", pending && "animate-breathe")} />
          {options.map(([v, text]) => (
            <button
              key={v}
              type="button"
              data-tab
              aria-pressed={v === shown}
              onClick={() => pick(v)}
              className={cx("relative rounded-full px-3 py-1 text-[13px] transition-colors", v === shown ? (tone?.(v) ?? "text-fg") : "text-fg-3 hover:text-fg")}
            >
              {text}
            </button>
          ))}
        </div>
      </div>
      {footer?.(shown)}
      <ErrorLine error={error} />
    </div>
  );
}

/** The neutral chip a board card shows at the right of its title row: "↑ High" or "↓ Low", nothing for Normal. */
export function PriorityChip({ value }: { value: Priority | undefined }) {
  const c = priorityChip(value);
  return c && <span className={cx("chip shrink-0", c.className)} title="Priority">{c.text}</span>;
}
