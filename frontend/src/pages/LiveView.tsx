import { useMemo, useState } from "react";
import { Link } from "react-router";
import { Users } from "lucide-react";
import { useAgents, usePermissions } from "../hooks/lists";
import { cx } from "../lib/format";
import { relTimeShort } from "../lib/time";
import { useNow } from "../lib/useNow";
import { asksSince, liveTeam, loadTeam, pickTeam, saveTeam, teamsOf, type LiveCard, type LiveState } from "../lib/liveView";
import { Sticker } from "../components/Sticker";

/** Each state's dot and word. The accent only marks the live dot; status colours always come with their word. */
const TONE: Record<LiveState, { dot: string; text: string }> = {
  needs_you: { dot: "bg-warn animate-pulse-soft", text: "text-warn" },
  working: { dot: "bg-accent animate-pulse-soft", text: "text-fg-2" },
  waiting: { dot: "bg-info", text: "text-info" },
  idle: { dot: "bg-fg-3", text: "text-fg-3" },
};

/**
 * The Live view: one team at a glance. Its hub (the Lead, or the team's name) and a card per agent, Needs you first and
 * Idle last, dimmed. The agents list follows the event stream, so the page never needs a reload. Below 640px the hub
 * sits on top and the cards are a list under it.
 */
export default function LiveViewPage() {
  const agents = useAgents().items;
  const permissions = usePermissions().items;
  const [picked, setPicked] = useState<string | null>(() => loadTeam());
  const now = useNow(30_000);
  const teams = useMemo(() => teamsOf(agents ?? []), [agents]);
  const team = agents ? pickTeam(agents, picked) : null;
  const asks = useMemo(() => asksSince(permissions ?? []), [permissions]);
  const view = useMemo(() => (agents && team !== null ? liveTeam(agents, team, asks) : null), [agents, team, asks]);
  const pick = (t: string) => {
    setPicked(t);
    saveTeam(t);
  };

  return (
    <div className="mx-auto max-w-[1600px] px-5 py-6 max-sm:px-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h1 className="text-[20px] font-medium tracking-[-0.01em]">Live view</h1>
        {teams.length > 0 && team !== null && <TeamSwitcher teams={teams} value={team} onChange={pick} />}
      </div>

      {!agents && (
        <div className="mt-6 grid gap-6 sm:grid-cols-[260px_minmax(0,1fr)]" aria-busy="true" aria-label="Loading the Live view">
          <div className="skeleton h-48 rounded-2xl" />
          <div className="space-y-2">
            {[0, 1, 2, 3].map((i) => <div key={i} className="skeleton h-16 rounded-2xl" />)}
          </div>
        </div>
      )}

      {agents && !view && (
        <div className="panel mt-6 flex flex-col items-center gap-1.5 px-5 py-10 text-center">
          <Users className="mb-2 size-6 text-fg-2" aria-hidden />
          <p className="text-[13.5px] text-fg-2">No team yet.</p>
          <p className="text-[12.5px] text-fg-3">Give agents a group in their settings: each group shows here as a team.</p>
        </div>
      )}

      {view && (
        <div className="mt-6 grid items-start gap-6 sm:grid-cols-[260px_minmax(0,1fr)]">
          <Hub hub={view.hub} now={now} />
          {view.cards.length ? (
            <ul className="space-y-2" aria-label={`${view.team}'s agents`}>
              {view.cards.map((c) => (
                <li key={c.agent.id}>
                  <Card card={c} now={now} />
                </li>
              ))}
            </ul>
          ) : (
            <p className="panel px-5 py-6 text-[13px] text-fg-3">No other agent in {view.team} yet.</p>
          )}
        </div>
      )}
    </div>
  );
}

/** The `segmented` team picker; it scrolls inside itself when the teams don't fit, never the page. */
function TeamSwitcher({ teams, value, onChange }: { teams: string[]; value: string; onChange: (t: string) => void }) {
  return (
    <div role="group" aria-label="Team" className="flex max-w-full items-center overflow-x-auto rounded-full border border-line bg-ink-900 p-0.5">
      {teams.map((t) => (
        <button
          key={t}
          type="button"
          aria-pressed={t === value}
          onClick={() => onChange(t)}
          className={cx("shrink-0 whitespace-nowrap rounded-full px-3 py-1 text-[12.5px] transition-colors", t === value ? "bg-white/10 text-fg" : "text-fg-3 hover:text-fg")}
        >
          {t}
        </button>
      ))}
    </div>
  );
}

function StateChip({ card }: { card: LiveCard }) {
  const tone = TONE[card.state];
  return (
    <span className="chip shrink-0">
      <span className={cx("size-1.5 rounded-full", tone.dot)} aria-hidden />
      <span className={tone.text}>{card.label}</span>
    </span>
  );
}

function Since({ card, now }: { card: LiveCard; now: number }) {
  const t = relTimeShort(card.since, now);
  return t ? <span className="shrink-0 font-mono text-[11px] tabular-nums text-fg-3" title={card.since ?? undefined}>{t}</span> : null;
}

/** The team's Lead, which opens its chat, or the team's name when it has none. */
function Hub({ hub, now }: { hub: ReturnType<typeof liveTeam>["hub"]; now: number }) {
  if ("name" in hub) {
    return (
      <section className="panel flex flex-col items-center gap-2 px-5 py-8 text-center max-sm:flex-row max-sm:py-4 max-sm:text-left" aria-label="Team">
        <Users className="size-8 text-fg-2 max-sm:size-6" aria-hidden />
        <div className="min-w-0">
          <div className="eyebrow">Team</div>
          <div className="truncate text-[16px] font-medium tracking-[-0.01em]">{hub.name}</div>
          <div className="text-[12.5px] text-fg-3">No Lead</div>
        </div>
      </section>
    );
  }
  const c = hub.lead;
  return (
    <Link to={c.href} className="panel flex flex-col items-center gap-3 px-5 py-8 text-center transition-colors hover:bg-ink-800 max-sm:flex-row max-sm:py-4 max-sm:text-left" aria-label={`${c.agent.name}, Lead: ${c.label}`}>
      <Sticker avatar={c.agent.avatar} lead size={88} className="max-sm:hidden" />
      <Sticker avatar={c.agent.avatar} lead size={48} className="sm:hidden" />
      <div className="min-w-0 flex-1 space-y-1.5">
        <div className="eyebrow">Lead</div>
        <div className="truncate text-[16px] font-medium tracking-[-0.01em]">{c.agent.name}</div>
        <div className="flex items-center justify-center gap-2 max-sm:justify-start">
          <StateChip card={c} />
          <Since card={c} now={now} />
        </div>
        {c.line && <div className="line-clamp-2 text-[12.5px] text-fg-3">{c.line}</div>}
      </div>
    </Link>
  );
}

/** An agent's card: sticker, name, state, status line and since when; it opens the agent's chat. Idle is dimmed. */
function Card({ card: c, now }: { card: LiveCard; now: number }) {
  return (
    <Link
      to={c.href}
      data-state={c.state}
      className={cx("panel flex items-center gap-3 px-4 py-3 transition-colors hover:bg-ink-800", c.dim && "opacity-50 hover:opacity-100")}
    >
      <Sticker avatar={c.agent.avatar} size={40} />
      <div className="min-w-0 flex-1">
        <div className="flex items-center gap-2">
          <span className="min-w-0 truncate text-[13.5px] text-fg">{c.agent.name}</span>
          <span className="ml-auto flex shrink-0 items-center gap-2">
            <StateChip card={c} />
            <Since card={c} now={now} />
          </span>
        </div>
        <div className="truncate text-[12.5px] text-fg-3">{c.line || "No status line."}</div>
      </div>
    </Link>
  );
}
