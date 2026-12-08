import { Users } from "lucide-react";
import { Callout } from "./Callout";
import { ActionButton } from "./ActionButton";
import { groupChoiceText } from "../lib/startDelivery";

/** Start delivery's question when agents of more than one group work in the project and nobody planned it: which group
 *  delivers it. A button per group starts it with that group (its Lead and Devs build, its reviewers check); Cancel
 *  changes nothing. Focus goes to the first group when it opens. */
export function GroupChoice({ project, groups, what, picked, pending, onPick, onCancel }: { project: string; groups: string[]; what: "spec" | "ticket"; picked: string | null; pending: boolean; onPick: (group: string) => void; onCancel: () => void }) {
  return (
    <Callout tone="accent" icon={<Users />}>
      <div className="space-y-2" data-group-choice>
        <div>{groupChoiceText(project, groups, what)}</div>
        <div className="flex flex-wrap gap-2">
          {groups.map((g, i) => (
            <ActionButton key={g} variant="secondary" className="text-[12px]" autoFocus={i === 0} pending={pending && picked === g} pendingLabel={`Starting with ${g}…`} disabled={pending} onClick={() => onPick(g)} data-group={g}>
              <span className="font-mono">{g}</span>
            </ActionButton>
          ))}
          <button className="btn-ghost text-[12px]" disabled={pending} onClick={onCancel}>Cancel</button>
        </div>
      </div>
    </Callout>
  );
}
