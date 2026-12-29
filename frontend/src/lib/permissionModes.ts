// The permission modes the agent's settings offer. Claude Code has five; Codex runs with no approvals inside its sandbox
// (backend/src/codex.rs), so an agent on Codex has two: Plan only, and running without asking.
import type { HarnessId } from "./api";

export type PermissionMode = { value: string; label: string; hint: string };

const CLAUDE_MODES: PermissionMode[] = [
  { value: "auto", label: "Auto", hint: "Recommended. A safety classifier approves routine actions; risky ones are blocked or asked in chat." },
  { value: "default", label: "Ask", hint: "Anything outside the allowed list prompts you in chat." },
  { value: "acceptEdits", label: "Accept edits", hint: "File edits in the workspace are auto-approved." },
  { value: "plan", label: "Plan only", hint: "Read-only: the agent can explore and plan, not change anything." },
  { value: "bypassPermissions", label: "Bypass", hint: "Everything is allowed. Only for agents you fully trust." },
];

/**
 * The modes to pick from on `harness`, with `current` picked and `saved` on the agent. On Codex every mode but Plan only
 * is the one that runs without asking, and it keeps the agent's own as its value: picking it, or saving the agent on
 * Codex, doesn't lose the mode the agent has on Claude Code.
 */
export function permissionModes(harness: HarnessId, current: string, saved: string): PermissionMode[] {
  if (harness !== "codex") return CLAUDE_MODES;
  const own = [current, saved].find((m) => m && m !== "plan") ?? "auto";
  return [
    { value: own, label: "Runs without asking", hint: "It doesn't ask for approval. It writes only in its workspace, and has network access." },
    CLAUDE_MODES.find((m) => m.value === "plan")!,
  ];
}

/** What running on Codex means for the permissions of `name`, an agent in `mode`: said before it's switched or created. */
export const codexWarning = (name: string, mode: string) =>
  mode === "plan"
    ? `On Codex, ${name} never asks for permission. In Plan only it reads and changes nothing.`
    : `On Codex, ${name} never asks for permission: it runs without your approval, writes only in its workspace, and has network access.`;
