import type { Harness } from "../../lib/api";
import { codexWarning } from "../../lib/permissionModes";
import { ConfirmDialog } from "../../components/Dialog";

/** Asks before an agent goes to another harness: it starts a new session, and on Codex it stops asking for permission.
 *  `mode`: the permission mode it will have there. */
export function SwitchHarnessDialog({ name, mode, to, confirmLabel, onConfirm, onClose }: { name: string; mode: string; to: Harness; confirmLabel: string; onConfirm: () => void; onClose: () => void }) {
  return (
    <ConfirmDialog
      title={`Switch ${name} to ${to.label}?`}
      body={
        <div className="space-y-2 break-words">
          {to.id === "codex" && <p>{codexWarning(name, mode)}</p>}
          <p>It starts a new session: one harness can't resume the other's. Memory carries over.</p>
        </div>
      }
      confirmLabel={confirmLabel}
      onConfirm={onConfirm}
      onClose={onClose}
    />
  );
}
