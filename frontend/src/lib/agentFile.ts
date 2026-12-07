// An agent exported to a file and imported into another Loft (#978): only what defines it, never what is private to
// this Mac or this person (memories, chat, workspace, projects, group, permissions, secrets).
import type { Agent, Avatar, QuietWindow } from "./api";

/** The file's format. A file from a newer one is refused: this Loft can't tell what it would leave out. */
export const AGENT_FILE_VERSION = 1;
/** The largest file read: an agent's definition is a few KB. */
export const MAX_AGENT_FILE = 256 * 1024;

export type AgentFile = {
  loft_agent: number;
  name: string;
  role: string;
  prompt: string;
  personality: string;
  model: string;
  interval_minutes: number;
  quiet_hours: QuietWindow[];
  avatar: Avatar;
};

/** The file for `a`: its definition only, field by field, so nothing else on the agent can slip in. */
export function agentFile(a: Agent): AgentFile {
  return {
    loft_agent: AGENT_FILE_VERSION,
    name: a.name,
    role: a.role ?? "custom",
    prompt: a.prompt,
    personality: a.personality,
    model: a.model,
    interval_minutes: a.interval_minutes,
    quiet_hours: a.quiet_hours ?? [],
    avatar: { svg: a.avatar.svg },
  };
}

/** `<name>.loft-agent.json`, with only letters, digits, spaces, dots, dashes and underscores kept from the name. */
export const agentFileName = (name: string) => `${name.replace(/[^\p{L}\p{N} ._-]/gu, "").trim() || "agent"}.loft-agent.json`;

const NOT_AN_AGENT = "This isn't a Loft agent file.";

/**
 * The agent in a file's text, or why it's refused. Only the known fields are kept, each checked for its type; the
 * server checks the rest (role, schedule, the sticker's SVG) when the agent is created.
 */
export function parseAgentFile(text: string, size: number): { file: AgentFile } | { error: string } {
  if (size > MAX_AGENT_FILE) return { error: `This file is too big for an agent file (over ${MAX_AGENT_FILE / 1024} KB).` };
  let v: unknown;
  try {
    v = JSON.parse(text);
  } catch {
    return { error: NOT_AN_AGENT };
  }
  if (!v || typeof v !== "object" || Array.isArray(v)) return { error: NOT_AN_AGENT };
  const o = v as Record<string, unknown>;
  const version = o.loft_agent;
  if (typeof version !== "number" || !Number.isInteger(version) || version < 1) return { error: NOT_AN_AGENT };
  if (version > AGENT_FILE_VERSION) return { error: "This agent file comes from a newer Loft: update Loft to import it." };
  const str = (k: string) => (typeof o[k] === "string" ? (o[k] as string) : null);
  const [name, role, prompt, personality, model] = ["name", "role", "prompt", "personality", "model"].map(str);
  const avatar = o.avatar as Record<string, unknown> | undefined;
  const interval = o.interval_minutes;
  if (
    name === null || !name.trim() || role === null || prompt === null || personality === null || model === null ||
    typeof interval !== "number" || !Number.isInteger(interval) || interval < 0 ||
    !Array.isArray(o.quiet_hours) || !avatar || typeof avatar.svg !== "string"
  ) {
    return { error: NOT_AN_AGENT };
  }
  return {
    file: { loft_agent: version, name: name.trim(), role, prompt, personality, model, interval_minutes: interval, quiet_hours: o.quiet_hours as QuietWindow[], avatar: { svg: avatar.svg } },
  };
}

/** `name`, or with the first free suffix " (2)", " (3)"… when an agent already has it (case aside). */
export function uniqueName(name: string, taken: string[]): string {
  const used = new Set(taken.map((t) => t.trim().toLowerCase()));
  if (!used.has(name.toLowerCase())) return name;
  for (let n = 2; ; n++) {
    const next = `${name} (${n})`;
    if (!used.has(next.toLowerCase())) return next;
  }
}

/**
 * What Import sends to `POST /api/agents`, the New agent dialog's path, and a note when it differs from the file. A Lead
 * comes in as Custom when it has no group or its group already has a Lead: creating it must never change another agent.
 */
export function importPayload(f: AgentFile, group: string, projects: string[], agents: Pick<Agent, "name" | "group" | "role">[]) {
  const g = group.trim();
  const hasLead = agents.some((a) => a.role === "lead" && (a.group ?? "").trim() === g);
  const asCustom = f.role === "lead" && (!g || hasLead);
  const payload = {
    name: uniqueName(f.name, agents.map((a) => a.name)),
    group: g,
    projects,
    role: asCustom ? "custom" : f.role,
    prompt: f.prompt,
    personality: f.personality,
    model: f.model,
    interval_minutes: f.interval_minutes,
    quiet_hours: f.quiet_hours,
    avatar: f.avatar,
  };
  const note = !asCustom ? "" : g ? `${g} already has a Lead: it comes in as Custom.` : "Only an agent with a group can be Lead: it comes in as Custom.";
  return { payload, note };
}
