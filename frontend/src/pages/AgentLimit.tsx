import { useState } from "react";
import { api, type SettingsView } from "../lib/api";
import { MAX_AGENTS } from "../lib/format";
import { useAction } from "../lib/useAction";
import { ErrorLine } from "../components/Callout";
import { SlotsField } from "../components/SlotsField";

/** Settings → General → Agents' row: how many agents Loft may have before agents can't create more. Saved on its own
 *  as soon as it's typed, as the CI slots are, not with the page's Save. `saved`: undefined on an older server. */
export function AgentLimit({ saved = MAX_AGENTS.default, onSaved }: { saved?: number; onSaved: (v: SettingsView) => void }) {
  const save = useAction();
  const [done, setDone] = useState(false);
  const choose = (n: number) =>
    save.run(async () => {
      onSaved(await api.saveSettings({ max_agents: n }));
      setDone(true);
      return true;
    });
  return (
    <div className="space-y-1.5 py-3">
      <div className="flex items-center gap-3">
        <div className="min-w-0 flex-1">
          <div className="flex items-baseline gap-2 text-[13.5px] text-fg">
            Agent limit
            <span role="status" className="text-[12px] text-good">{done && "Saved"}</span>
          </div>
          <p className="text-[11.5px] text-fg-3">With this many agents in Loft, agents can't create more. You can always create one from the dashboard.</p>
        </div>
        <SlotsField
          value={saved}
          max={MAX_AGENTS.max}
          label="agents"
          name="Agent limit"
          refused={`The agent limit must be a whole number from ${MAX_AGENTS.min} to ${MAX_AGENTS.max}`}
          busy={save.busy}
          invalid={!!save.error}
          onChoose={choose}
          onRefuse={(why) => {
            setDone(false);
            save.setError(why);
          }}
        />
      </div>
      <ErrorLine error={save.error} />
    </div>
  );
}
