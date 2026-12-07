// An agent exported to a file and imported into another Loft (#978): only what defines it, never what is private to
// this Mac or this person (memories, chat, workspace, projects, group, permissions, secrets).
import type { Agent, Avatar, QuietWindow } from "./api";
import { fmtInterval } from "./format.ts";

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
    // As it is: the import takes every model an agent runs on (MODEL), so none changes silently.
    model: a.model,
    interval_minutes: a.interval_minutes,
    quiet_hours: a.quiet_hours ?? [],
    avatar: { svg: a.avatar.svg },
  };
}

/** `<name>.loft-agent.json`, with only letters, digits, spaces, dots, dashes and underscores kept from the name. */
export const agentFileName = (name: string) => `${name.replace(/[^\p{L}\p{N} ._-]/gu, "").trim() || "agent"}.loft-agent.json`;

const NOT_AN_AGENT = "This isn't a Loft agent file.";
/** The roles a file may name: the server's `planning::is_role`. */
const ROLES = ["lead", "dev", "code_reviewer", "qa", "security", "designer", "custom"];
/** The models a file may name: the agent settings' four, each also with its 1M-context `[1m]` variant ("opus[1m]"). */
const MODEL = /^(haiku|sonnet|opus|fable)(\[1m\])?$/;
/** Roles that come in as Custom: a Lead takes over its group, and a reviewer's verdict counts on the project's PRs. */
const CUSTOM_ON_IMPORT: Record<string, string> = { lead: "Lead", code_reviewer: "Code reviewer", qa: "QA", security: "Security" };

/**
 * Characters that can hide text or turn it around, by Unicode property so no list needs chasing: default-ignorable
 * code points (zero-width spaces, tag characters, variation selectors, Hangul fillers…), bidi controls, the line and
 * paragraph separators, U+2800 and the interlinear annotation marks, and lone surrogates. Text keeps the five that
 * real writing needs (SOFT HYPHEN, ZWNJ and ZWJ for Persian words and emoji like 👩‍💻, VS15 and VS16 for emoji style),
 * but not three or more of them in a row, which no writing needs. A name keeps none of them, nor NBSP, so it can't
 * pass for another agent's.
 */
const IN_TEXT = "­‌‍︎️";
const HIDDEN = String.raw`\p{Default_Ignorable_Code_Point}\p{Bidi_Control}  ⠀￹-￻\uD800-\uDFFF`;
const HIDDEN_IN_TEXT = new RegExp(String.raw`[${IN_TEXT}]{3,}|(?![${IN_TEXT}])[${HIDDEN}]|(?![\t\n\r])\p{Cc}`, "u");
const HIDDEN_IN_NAME = new RegExp(String.raw`[${HIDDEN}\p{Cc} ]`, "u");

/**
 * The first hidden character in `s` (see HIDDEN, or a control character, with tab and newline allowed when `lines`), as
 * "U+XXXX", or null. They could hide instructions in an imported prompt, or make a name pass for another agent's.
 */
function hiddenChar(s: string, lines: boolean): string | null {
  const c = (lines ? HIDDEN_IN_TEXT : HIDDEN_IN_NAME).exec(s)?.[0];
  return c ? `U+${c.codePointAt(0)!.toString(16).toUpperCase().padStart(4, "0")}` : null;
}
const HHMM = /^([01]\d|2[0-3]):[0-5]\d$/;

/** Whether `w` is a working-hours window as the server stores it: days 0 (Monday) to 6, start and end as HH:MM. */
const isWindow = (w: unknown) => {
  const o = w as Record<string, unknown> | null;
  return !!o && typeof o === "object" && Array.isArray(o.days) && o.days.every((d) => Number.isInteger(d) && d >= 0 && d <= 6) &&
    typeof o.start === "string" && HHMM.test(o.start) && typeof o.end === "string" && HHMM.test(o.end);
};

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
    name === null || !name.trim() || [...name.trim()].length > 100 || prompt === null || personality === null || role === null || model === null ||
    typeof interval !== "number" || !Number.isInteger(interval) || interval < 0 ||
    !Array.isArray(o.quiet_hours) || !o.quiet_hours.every(isWindow) || !avatar || typeof avatar.svg !== "string"
  ) {
    return { error: NOT_AN_AGENT };
  }
  for (const [field, text] of [["name", name], ["prompt", prompt], ["personality", personality]]) {
    const c = hiddenChar(text, field !== "name");
    if (c) return { error: `This agent's ${field} has a hidden character (${c}), which could hide what it says: Loft won't import it.` };
  }
  if (!ROLES.includes(role)) return { error: `This agent file names a role Loft doesn't have ("${role.slice(0, 40)}").` };
  if (!MODEL.test(model)) return { error: `This agent file names a model Loft doesn't run ("${model.slice(0, 40)}"): it takes Haiku, Sonnet, Opus or Fable, with or without [1m].` };
  return {
    file: {
      loft_agent: version, name: name.trim(), role, prompt, personality, model, interval_minutes: interval,
      quiet_hours: (o.quiet_hours as QuietWindow[]).map((w) => ({ days: w.days, start: w.start, end: w.end })), avatar: { svg: avatar.svg },
    },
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
 * What Import sends to `POST /api/agents`, the New agent dialog's path, and notes where it differs from the file. Its
 * schedule starts off: it would wake on its own and act on the file's instructions before the user said a word. A Lead
 * comes in as Custom: creating a Lead takes the role from its group's Lead, and only the server knows who that is now.
 * So does a reviewer (Code reviewer, QA, Security): its verdicts gate the project's PRs, so the user gives it that role.
 */
export function importPayload(f: AgentFile, group: string, projects: string[], taken: string[]) {
  const payload = {
    name: uniqueName(f.name, taken),
    group: group.trim(),
    projects,
    role: CUSTOM_ON_IMPORT[f.role] ? "custom" : f.role,
    prompt: f.prompt,
    personality: f.personality,
    model: f.model,
    interval_minutes: 0,
    quiet_hours: f.quiet_hours,
    avatar: f.avatar,
  };
  const notes = [
    CUSTOM_ON_IMPORT[f.role] ? `It comes in as Custom: make it ${CUSTOM_ON_IMPORT[f.role]} in its settings.` : "",
    f.interval_minutes ? `Its schedule (${fmtInterval(f.interval_minutes)}) is off until you turn it on.` : "",
  ].filter(Boolean);
  return { payload, notes };
}
