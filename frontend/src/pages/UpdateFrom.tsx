import { useCallback, useEffect, useState } from "react";
import { TriangleAlert } from "lucide-react";
import { api, type UpdateStatus } from "../lib/api";
import { useServerEvents, type ServerEvent } from "../lib/events";
import { cx } from "../lib/format";
import { Callout } from "../components/Callout";
import { SettingsField } from "../components/SettingsField";
import { UPDATE_BRANCHES, runningOn, switchWarning, updateView } from "../lib/updateFrom";

/** Settings → Preferences, under auto-update: the branch of origin Loft follows, the Update status (the branch and
 * commit it runs, or why it can't update), and the warning before a switch. `saved` is the setting in effect; ""
 * follows the checkout's own branch, which shows until the user types. */
export function UpdateFrom({ saved, onChange }: { saved: string; onChange: (v: string) => void }) {
  const [status, setStatus] = useState<UpdateStatus | null>(null);
  // What the user typed; null until they do, so an untouched field saves nothing new.
  const [typed, setTyped] = useState<string | null>(null);
  useEffect(() => {
    api.update().then(setStatus).catch(() => {});
  }, []);
  useServerEvents(
    useCallback((e: ServerEvent) => {
      if (e.type === "update") setStatus(e.status);
    }, []),
  );
  const following = saved || status?.branch || "";
  const shown = typed ?? (following || UPDATE_BRANCHES[0]);
  const warning = typed === null ? null : switchWarning(typed, following);
  const view = status && updateView(status);
  return (
    <div className="space-y-2 pb-3">
      <SettingsField label="Update from" hint="The branch of origin Loft follows. Pick one or type its name." help="Switching fetches the branch, checks it out, rebuilds Loft and restarts once no agent runs. Refused while Loft's checkout has changes or commits that aren't on origin.">
        {(id) => (
          <>
            <input
              id={id}
              list={`${id}-branches`}
              className="input font-mono"
              autoComplete="off"
              spellCheck={false}
              value={shown}
              onChange={(e) => {
                setTyped(e.target.value);
                onChange(e.target.value.trim());
              }}
            />
            <datalist id={`${id}-branches`}>
              {UPDATE_BRANCHES.map((b) => <option key={b} value={b} />)}
            </datalist>
          </>
        )}
      </SettingsField>
      {view && (
        <div role="status" className="flex flex-wrap items-baseline gap-x-1.5 font-mono text-[11.5px] text-fg-3 [overflow-wrap:anywhere]">
          <span className={cx("size-1.5 shrink-0 self-center rounded-full", view.dot)} />
          <span>{view.label}</span>
          <span className="text-fg-2">· {runningOn(status)}</span>
          {(status.phase === "blocked" || status.phase === "error") && <span className="basis-full font-sans">{view.title}</span>}
        </div>
      )}
      {warning && (
        <Callout tone="warn" icon={<TriangleAlert />}>
          {warning}
        </Callout>
      )}
    </div>
  );
}
