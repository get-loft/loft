import { useState } from "react";
import { ChevronDown } from "lucide-react";
import { api, harnessOf, type Agent, type HarnessId } from "../../lib/api";
import { canEditShared, useOrg } from "../../lib/org";
import { errorText } from "../../lib/useAction";
import { cx } from "../../lib/format";
import { harnessIn, modelIn, useHarnesses } from "../../hooks/useHarnesses";

/** A select drawn as a line of small text with a chevron, for the row under the chat box: the short `shown` name, with
 *  the native select laid over it, invisible, so it's as wide as the name and still opens the system's list. */
function Pick({ label, shown, value, onChange, disabled, children }: { label: string; shown: string; value: string; onChange: (v: string) => void; disabled?: boolean; children: React.ReactNode }) {
  return (
    <span className={cx("relative flex min-w-0 shrink items-center gap-0.5 rounded-md px-1.5 py-0.5 transition", !disabled && "hover:bg-ink-800 hover:text-fg-2 focus-within:text-fg-2")}>
      <span aria-hidden className="truncate">{shown}</span>
      <ChevronDown aria-hidden className="size-3 shrink-0" />
      <select
        aria-label={label}
        value={value}
        disabled={disabled}
        onChange={(e) => onChange(e.target.value)}
        className="absolute inset-0 w-full cursor-pointer opacity-0 disabled:cursor-default"
      >
        {children}
      </select>
    </span>
  );
}

/** Under the chat box: the agent's harness (Claude Code or Codex), then a model of that harness, then its effort.
 *  Each change is saved at once and applies from the next run; a new harness starts a new session. */
export function ModelPicker({ agent, onError }: { agent: Agent; onError: (e: string | null) => void }) {
  const harnesses = useHarnesses();
  const org = useOrg();
  // What was just picked, shown until the saved agent comes back with it.
  const [pending, setPending] = useState<Partial<Agent> | null>(null);
  const shown = { ...agent, ...pending };
  const harness = harnessIn(harnesses, harnessOf(shown));
  const model = modelIn(harness, shown.model);
  const locked = !canEditShared(org, agent.shared_by);

  const save = (patch: Partial<Agent>) => {
    setPending(patch);
    onError(null);
    api
      .updateAgent(agent.id, patch)
      .catch((e) => onError(errorText(e)))
      .finally(() => setPending(null));
  };

  return (
    <span className="flex min-w-0 shrink-0 items-center" title={locked ? "Shared with your org: only whoever shared it, or an owner, changes its model" : undefined}>
      <Pick label="Harness" shown={harness.id === "claude" ? "Claude" : harness.label} value={harness.id} disabled={locked} onChange={(v) => save({ harness: v as HarnessId })}>
        {harnesses.map((h) => (
          <option key={h.id} value={h.id} disabled={!h.installed && h.id !== harness.id}>
            {h.label}{h.installed ? "" : " (not installed)"}
          </option>
        ))}
      </Pick>
      <span aria-hidden>·</span>
      <Pick label={`${harness.label} model`} shown={model.label} value={model.id} disabled={locked} onChange={(v) => save({ model: v })}>
        {harness.models.map((m) => (
          <option key={m.id} value={m.id}>
            {m.label}{m.description ? ` · ${m.description}` : ""}
          </option>
        ))}
        {!harness.models.some((m) => m.id === model.id) && <option value={model.id}>{model.label}</option>}
      </Pick>
      {model.efforts.length > 0 && (
        <>
          <span aria-hidden>·</span>
          <Pick label="Effort" shown={model.efforts.includes(shown.effort) ? shown.effort : "default effort"} value={model.efforts.includes(shown.effort) ? shown.effort : ""} disabled={locked} onChange={(v) => save({ effort: v })}>
            <option value="">default effort</option>
            {model.efforts.map((e) => <option key={e} value={e}>{e}</option>)}
          </Pick>
        </>
      )}
    </span>
  );
}
