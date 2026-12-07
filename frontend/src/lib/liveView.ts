/** The Live view without React: which team it shows, its hub, and each agent's card (state, text, since, order). */
import type { Agent, PermissionRequest } from "./api";
import { NEEDS_YOU_LABEL } from "./taskStatus.ts";
import { groupByTeam, teamOf } from "./team.ts";

type Store = Pick<Storage, "getItem" | "setItem">;

export type LiveAgent = Pick<
  Agent,
  "id" | "name" | "project" | "avatar" | "status" | "status_text" | "last_run_at"
> & Partial<Pick<Agent, "group" | "projects" | "role" | "running" | "waiting_on" | "waiting_since">>;

export type LiveState = "needs_you" | "working" | "waiting" | "idle";

export const STATE_LABEL: Record<LiveState, string> = { needs_you: NEEDS_YOU_LABEL, working: "Working", waiting: "Waiting", idle: "Idle" };

/** Needs you first, then Working, Waiting, and Idle last. */
const RANK: Record<LiveState, number> = { needs_you: 0, working: 1, waiting: 2, idle: 3 };

/** An agent's state: waiting for a permission or the user's answers is Needs you; running is Working, or Waiting once
 *  it has replied and waits on background work; anything else is Idle. */
export function stateOf(a: LiveAgent): LiveState {
  if (a.status === "waiting") return "needs_you";
  if (a.running && a.waiting_on?.length) return "waiting";
  if (a.running) return "working";
  return "idle";
}

/** When each agent's oldest pending ask (a permission or questions for the user) was made, by agent id. */
export function asksSince(asks: Pick<PermissionRequest, "agent_id" | "status" | "created_at">[]): Map<string, string> {
  const m = new Map<string, string>();
  for (const r of asks) {
    if (r.status !== "pending") continue;
    const t = m.get(r.agent_id);
    if (!t || r.created_at < t) m.set(r.agent_id, r.created_at);
  }
  return m;
}

/** Since when it has been in that state: its oldest pending ask for Needs you, its wait for Waiting, its run's start
 *  for Working. Idle has none: an agent doesn't say when its last run ended. */
export function sinceOf(a: LiveAgent, state = stateOf(a), asks: Map<string, string> = new Map()): string | null {
  if (state === "needs_you") return asks.get(a.id) ?? null;
  if (state === "waiting") return a.waiting_since ?? a.last_run_at;
  if (state === "working") return a.last_run_at;
  return null;
}

export type LiveCard = { agent: LiveAgent; state: LiveState; label: string; line: string; since: string | null; dim: boolean; href: string };

export function cardOf(a: LiveAgent, asks: Map<string, string> = new Map()): LiveCard {
  const state = stateOf(a);
  return { agent: a, state, label: STATE_LABEL[state], line: a.status_text.trim(), since: sinceOf(a, state, asks), dim: state === "idle", href: `/agents/${a.id}` };
}

/** Every team (a named group), A–Z. Agents with no group make no team. */
export const teamsOf = (agents: LiveAgent[]): string[] => groupByTeam(agents).map((g) => g.team).filter(Boolean);

/** The team's Lead, or null when it has none. */
export const leadOf = (agents: LiveAgent[], team: string): LiveAgent | null => agents.find((a) => teamOf(a) === team && a.role === "lead") ?? null;

/** The team to show: the last pick while it still exists, else the first team with a Lead, else the first team. */
export function pickTeam(agents: LiveAgent[], last: string | null): string | null {
  const teams = teamsOf(agents);
  if (last && teams.includes(last)) return last;
  return teams.find((t) => leadOf(agents, t)) ?? teams[0] ?? null;
}

export type LiveTeam = { team: string; hub: { lead: LiveCard } | { name: string }; cards: LiveCard[] };

/** The team's hub (its Lead, or its name) and a card for each of its other agents, in state order, then by name. */
export function liveTeam(agents: LiveAgent[], team: string, asks: Map<string, string> = new Map()): LiveTeam {
  const lead = leadOf(agents, team);
  const cards = agents
    .filter((a) => teamOf(a) === team && a !== lead)
    .map((a) => cardOf(a, asks))
    .sort((x, y) => RANK[x.state] - RANK[y.state] || x.agent.name.localeCompare(y.agent.name, undefined, { sensitivity: "base" }));
  return { team, hub: lead ? { lead: cardOf(lead, asks) } : { name: team }, cards };
}

const KEY = "loft:live-view-team";

export function loadTeam(storage?: Store): string | null {
  try {
    return (storage ?? localStorage).getItem(KEY);
  } catch {
    return null;
  }
}

export function saveTeam(team: string, storage?: Store) {
  try {
    (storage ?? localStorage).setItem(KEY, team);
  } catch {
    /* storage unavailable */
  }
}
