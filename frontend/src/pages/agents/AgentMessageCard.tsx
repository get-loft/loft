import { type ReactNode, useLayoutEffect, useRef, useState } from "react";
import { Link } from "react-router";
import type { Agent, Task } from "../../lib/api";
import { useTasks } from "../../hooks/lists";
import { cx } from "../../lib/format";
import { Sticker } from "../../components/Sticker";
import { ComponentFrame } from "./ComponentFrame";
import { ShowAll } from "./Components";

/** Past this height (about 8 lines of chat text) a message is cut, with a fade and Show all. */
const SHORT_HEIGHT = 184;
/** Only a message clearly taller than that is cut, so Show all never opens a line or two. */
const CUT_SLACK = 60;

/** A message one agent sent another (`message_agent`), as a card (#1210): a head line with both agents and the kind
 *  mark, the ticket it is about, then its text (`children`, the chat's Markdown), cut past about 8 lines with Show all.
 *  An agent that no longer exists shows its stored name without an avatar. */
export function AgentMessageCard({ from, to, mark, ticket, cancelled = false, pending = false, children }: {
  from: { agent?: Agent; name: string };
  to: { agent?: Agent; name: string };
  /** The kind mark at the end of the head line ("Needs action", FYI), or none. */
  mark: ReactNode;
  /** The `message_ticket_key` it names: `owner/repo#N`, `#N`, or a Loft issue id. */
  ticket?: string | null;
  cancelled?: boolean;
  /** The send has no result yet: the names pulse (opacity only, so the head line and its rule stay put). */
  pending?: boolean;
  children: ReactNode;
}) {
  const body = useRef<HTMLDivElement>(null);
  const [all, setAll] = useState(false);
  const [long, setLong] = useState(false);
  useLayoutEffect(() => {
    if (body.current) setLong(body.current.scrollHeight > SHORT_HEIGHT + CUT_SLACK);
  }, [children]);
  const cut = long && !all;
  const who = (p: { agent?: Agent; name: string }) => (
    <span className="inline-flex items-center gap-1.5">
      {p.agent && <Sticker avatar={p.agent.avatar} lead={p.agent.role === "lead"} shared={!!p.agent.shared_by} size={16} />}
      {p.name}
    </span>
  );
  return (
    <ComponentFrame className="w-full overflow-hidden">
      <div className="relative flex flex-wrap items-center gap-x-2 gap-y-1 border-b border-line px-3.5 py-2 text-[13px] font-medium">
        <span className="sr-only">Message from {from.name} to {to.name}{mark ? "," : ""}</span>
        <span aria-hidden className={cx("flex flex-wrap items-center gap-x-2 gap-y-1", pending && "animate-pulse")}>
          {who(from)}
          <span className="font-normal text-fg-3">→</span>
          {who(to)}
        </span>
        {mark && <span className="ml-auto">{mark}</span>}
      </div>
      {ticket && !cancelled && (
        <div className="flex flex-wrap gap-1.5 px-3.5 pt-2.5">
          <TicketChip ticket={ticket} />
        </div>
      )}
      <div className="relative">
        <div
          ref={body}
          tabIndex={long ? -1 : undefined}
          className={cx("prose-chat px-3.5 pt-2.5 pb-3 focus-visible:outline-none", cut && "overflow-hidden", cancelled && "text-fg-3!")}
          style={cut ? { maxHeight: SHORT_HEIGHT } : undefined}
        >
          {children}
        </div>
        {cut && <div aria-hidden className="pointer-events-none absolute inset-x-0 bottom-0 h-14 bg-linear-to-t from-ink-900" />}
      </div>
      {cut && <ShowAll label="Show all" area={body} onOpen={() => setAll(true)} />}
    </ComponentFrame>
  );
}

/** The kind mark on an agent message: Needs action (accent, with a dot), as text so it never relies on colour. */
export function NeedsActionMark() {
  return (
    <span className="inline-flex items-center gap-1.5 whitespace-nowrap font-mono text-[11px] font-normal text-accent">
      <span aria-hidden className="size-1.5 rounded-full bg-current" />
      Needs action
    </span>
  );
}

/** A ticket key with a number: `owner/repo#N`, `#N` or `N`. */
const TICKET_KEY = /^(?:([\w.-]+\/[\w.-]+)?#)?(\d+)$/;

/** The issue a ticket key names, among the issues Loft lists: by its GitHub number (and repo when the key has one), or its id. */
export function ticketIssue(key: string, all: Task[]): Task | undefined {
  const m = TICKET_KEY.exec(key.trim());
  if (!m) return all.find((t) => t.id === key.trim());
  const n = Number(m[2]);
  const repo = m[1]?.toLowerCase();
  const found = all.filter((t) => t.github?.number === n && (!repo || t.github.repo.toLowerCase() === repo));
  // A bare number that more than one repo has names none of them for sure.
  return found.length === 1 ? found[0] : undefined;
}

/** The ticket a message is about, as a chip: "issue", its number and title. It opens the issue in Loft, or on GitHub
 *  when Loft doesn't list it. */
function TicketChip({ ticket }: { ticket: string }) {
  const t = ticketIssue(ticket, useTasks().items ?? []);
  const key = TICKET_KEY.exec(ticket.trim());
  const gh = key?.[1] ? key : null;
  const num = t?.github ? `#${t.github.number}` : key ? `#${key[2]}` : ticket.trim();
  const label = t ? `${num} ${t.title}` : num;
  const cls = "chip max-w-full gap-1.5 text-[12px] hover:bg-white/[0.08]";
  const inner = (
    <>
      <span className="font-mono text-fg-3">issue</span>
      <span className="truncate font-sans">{label}</span>
    </>
  );
  if (t) return <Link to={`/issues/${t.id}`} aria-label={`Issue ${label}`} title={ticket} className={cls}>{inner}</Link>;
  if (gh) return <a href={`https://github.com/${gh[1]}/issues/${gh[2]}`} target="_blank" rel="noopener noreferrer" aria-label={`Issue ${label}`} title={ticket} className={cls}>{inner}</a>;
  return <span title={ticket} className="chip max-w-full gap-1.5 text-[12px]">{inner}</span>;
}
