import { useEffect, useRef, useState } from "react";
import { api, type SettingsView } from "../lib/api";
import { useCiQueue } from "../hooks/useCiQueue";
import { useMachine } from "../hooks/useOffered";
import { CI_SLOTS_REFUSED, parseSlots } from "../lib/loftCi";
import { useAction } from "../lib/useAction";
import { ErrorLine } from "../components/Callout";
import { CiQueueRows } from "../components/LoftCiQueue";
import { SettingsCard } from "../components/SettingsCard";

/** Loft CI on this machine: how many CI runs go at once (the CI slots, saved on their own as soon as they're typed, not
 *  with the page's Save) and the whole queue, of every project, live. `saved`: the CI slots the page read. */
export function LoftCiSettings({ saved, onSaved }: { saved: number; onSaved: (v: SettingsView) => void }) {
  const mac = useMachine();
  const { queue, failed, reload, retry } = useCiQueue();
  const [slots, setSlots] = useState(saved);
  // Changed elsewhere (another tab), the queue says so.
  useEffect(() => {
    if (queue) setSlots(queue.ci_slots);
  }, [queue]);
  const save = useAction();
  const choose = (n: number) =>
    save.run(async () => {
      const v = await api.saveCiSlots(n);
      setSlots(v.settings.ci_slots ?? n);
      onSaved(v);
      reload();
      return true;
    });
  const running = queue?.running ?? [];
  const waiting = queue?.waiting ?? [];
  return (
    <SettingsCard
      id="loft-ci"
      title="Loft CI"
      description={`How many CI runs go at once on this ${mac}. Each project runs one at a time, whatever the number.`}
      action={<SlotsField value={slots} busy={save.busy} invalid={!!save.error} onChoose={choose} onRefuse={save.setError} />}
      stackAction
      error={save.error}
    >
      {failed ? (
        <ErrorLine error={`Couldn't read Loft CI's queue: ${failed}`} onRetry={retry} />
      ) : !queue ? (
        <div className="space-y-2" aria-busy="true" aria-label="Loading Loft CI's queue">
          {[0, 1].map((n) => <div key={n} className="skeleton h-9 rounded-lg" />)}
        </div>
      ) : running.length + waiting.length === 0 ? (
        <p className="text-[12.5px] text-fg-3">No CI run is running or waiting. A ticket's CI run shows here when its Dev submits it.</p>
      ) : (
        <div className="space-y-3">
          <div>
            <h4 className="eyebrow">Running · {running.length} of {slots}</h4>
            <CiQueueRows runs={running} />
          </div>
          {waiting.length > 0 && (
            <div>
              <h4 className="eyebrow">Waiting · {waiting.length}</h4>
              <CiQueueRows runs={waiting} />
            </div>
          )}
        </div>
      )}
    </SettingsCard>
  );
}

/** The CI slots: saved on Enter or on leaving the field. One refused goes back to the number saved. */
function SlotsField({ value, busy, invalid, onChoose, onRefuse }: { value: number; busy: boolean; invalid: boolean; onChoose: (n: number) => Promise<unknown>; onRefuse: (why: string | null) => void }) {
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
    if (n === null) onRefuse(CI_SLOTS_REFUSED);
    else if (n !== value && (await onChoose(n))) return;
    setDraft(String(value));
  };
  return (
    <label className="flex shrink-0 items-center gap-2.5 text-[12.5px] text-fg-2">
      <input
        className="input w-16 px-2 py-1.5 text-center font-mono text-[12.5px] tabular-nums max-sm:h-11"
        type="number"
        min={1}
        step={1}
        value={draft}
        readOnly={busy}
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
      CI slots
    </label>
  );
}
