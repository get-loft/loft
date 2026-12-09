// The Components an agent placed in its reply with `show` (the message's meta.components), drawn under its text.
import { useContext, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { ChevronDown, CircleDot, ExternalLink, GitPullRequest, Quote, Table } from "lucide-react";
import { useTasks } from "../../hooks/lists";
import { mergeOrder, namedPrs, parseRefs, refLabel } from "../../lib/prRefs";
import { PullRequestCard } from "./PullRequestCard";
import { PrsContext, PrsFrame, Row, prKey } from "./TaggedPrs";
import { IssueCard, githubIssue, issueFor } from "./IssueCard";

/** One Component as the message keeps it: its name, its data and its plain-text version. */
export type Placed = { name: string; data: any; text: string };

type Cell = string | number;
type TableData = { title?: string; columns: string[]; rows: Cell[][] };

const isCell = (c: unknown) => typeof c === "string" || typeof c === "number";

/** The table's data when the web can draw it. */
function tableData(d: any): TableData | null {
  if (!d || !Array.isArray(d.columns) || !d.columns.every((c: unknown) => typeof c === "string")) return null;
  if (!Array.isArray(d.rows) || !d.rows.every((r: unknown) => Array.isArray(r) && r.every(isCell))) return null;
  if (d.title !== undefined && typeof d.title !== "string") return null;
  return d;
}

const PR_LINK = /^https:\/\/github\.com\/[\w.-]+\/[\w.-]+\/pull\/\d{1,9}\/?$/;
const text = (v: unknown) => typeof v === "string" && v.trim() !== "";

/** A link the chat may open: http(s), or a path on this Loft. */
const safeLink = (u: unknown): u is string => typeof u === "string" && (/^https?:\/\//i.test(u) || (u.startsWith("/") && !u.startsWith("//")));

/** Each Component the web draws, and whether its data can be drawn. */
const DRAWN: Record<string, (data: any) => boolean> = {
  table: (d) => tableData(d) !== null,
  pull_requests: (d) => Array.isArray(d?.pull_requests) && d.pull_requests.length > 0 && d.pull_requests.every((u: unknown) => typeof u === "string" && PR_LINK.test(u.trim())),
  issue: (d) => typeof d?.url === "string" && (!!githubIssue(d.url) || /^\/issues\/[\w-]+$/.test(d.url.trim())),
  quote: (d) => text(d?.text) && text(d?.by) && (d.where === undefined || typeof d.where === "string") && (d.link === undefined || typeof d.link === "string"),
};

const draws = (c: Placed) => !!DRAWN[c.name]?.(c.data);

/** A message's text without the text versions of the Components the web draws (the backend appends each to the
 * text), and those Components. One it can't draw keeps its text version, as chat text. */
export function splitComponents(content: string, meta: any): { text: string; drawn: Placed[] } {
  const list: Placed[] = Array.isArray(meta?.components) ? meta.components.filter((c: any) => c && typeof c.name === "string") : [];
  let rest = content;
  const kept: string[] = [];
  const drawn: Placed[] = [];
  for (const c of [...list].reverse()) {
    const text = c.text ?? "";
    if (!rest.endsWith(text)) continue;
    rest = rest.slice(0, rest.length - text.length).trimEnd();
    if (draws(c)) drawn.unshift(c);
    else kept.unshift(text);
  }
  return { text: [rest, ...kept].filter(Boolean).join("\n\n"), drawn };
}

/** The pull requests and issues a reply places (as prKey, and as their links), so their guessed cards are skipped. */
export function placedRefs(list: Placed[]): { prs: string[]; issues: string[] } {
  const prs = list.filter((c) => c.name === "pull_requests").flatMap((c) => c.data.pull_requests as string[]);
  return {
    prs: prs.flatMap((u) => parseRefs(u).map((r) => prKey(r.slug ?? "", r.number))),
    issues: list.filter((c) => c.name === "issue").map((c) => c.data.url as string),
  };
}

/** The Components of a reply, in the order the agent placed them, 8px apart. `project`: the agent's, for how a pull
 *  request is named. */
export function MessageComponents({ list, project = "", className }: { list: Placed[]; project?: string; className?: string }) {
  if (!list.length) return null;
  const one = (c: Placed, i: number) => {
    if (c.name === "table") return <TableComponent key={i} data={tableData(c.data)!} />;
    if (c.name === "pull_requests") return <PullRequestsComponent key={i} urls={c.data.pull_requests} project={project.trim()} />;
    if (c.name === "issue") return <IssueComponent key={i} url={c.data.url.trim()} />;
    if (c.name === "quote") return <QuoteComponent key={i} data={c.data} />;
    return null;
  };
  return <div className={`space-y-2 ${className ?? ""}`}>{list.map(one)}</div>;
}

/** A pull request or issue Loft doesn't track: its reference and its link, nothing else. */
function PlainRef({ icon, label, url }: { icon: ReactNode; label: string; url: string }) {
  return (
    <div className="flex min-w-0 items-center gap-2 px-4 py-2.5">
      <span className="shrink-0 text-fg-3 [&>svg]:size-3.5" aria-hidden>{icon}</span>
      <span className="shrink-0 font-mono text-[11px] text-fg-3">{label}</span>
      <a href={url} target="_blank" rel="noopener noreferrer" className="inline-flex min-w-0 items-center gap-1 text-[13px] text-accent hover:underline">
        <span className="truncate">{url.replace(/^https?:\/\//, "")}</span>
        <ExternalLink className="size-3 shrink-0" aria-hidden />
      </a>
    </div>
  );
}

/** The `pull_requests` Component: one tracked pull request is its full card; more are the list card, in the order
 *  the agent gave, each tracked one today's row with Merge, an untracked one a plain row. */
function PullRequestsComponent({ urls, project }: { urls: string[]; project: string }) {
  const all = useContext(PrsContext);
  const items = urls.map((u) => {
    const ref = parseRefs(u.trim())[0];
    return { url: u.trim(), slug: ref.slug ?? "", number: ref.number, pr: namedPrs(u, project, all)[0] };
  }).filter((x, i, list) => list.findIndex((y) => prKey(y.slug, y.number) === prKey(x.slug, x.number)) === i);
  const tracked = items.flatMap((x) => (x.pr ? [x.pr] : []));
  if (items.length === 1 && items[0].pr) return <PullRequestCard pr={items[0].pr} />;
  // Stacking comes from the merge order; the rows keep the agent's order.
  const rows = mergeOrder(tracked);
  return (
    <PrsFrame count={items.length}>
      {items.map((x) => {
        const row = x.pr && rows.find((r) => r.pr === x.pr);
        return row
          ? <Row key={x.url} row={row} position={null} numbered={false} label={refLabel(row.pr, tracked, project)} />
          : <PlainRef key={x.url} icon={<GitPullRequest />} label={`${x.slug}#${x.number}`} url={x.url} />;
      })}
    </PrsFrame>
  );
}

/** The `issue` Component: the issue's card, or a plain row in a component-frame for one Loft doesn't know. */
function IssueComponent({ url }: { url: string }) {
  const all = useTasks().items ?? [];
  const task = issueFor(url, all);
  if (task) return <IssueCard task={task} all={all} />;
  const gh = githubIssue(url);
  return (
    <div className="overflow-hidden rounded-2xl border border-line-strong bg-ink-900/80">
      <PlainRef icon={<CircleDot />} label={gh ? `${gh.repo}#${gh.number}` : "Issue"} url={url} />
    </div>
  );
}

/** The `quote` Component: who said it and where, then the words (6 lines, then Show all). Not a link to a message. */
export function QuoteComponent({ data }: { data: { text: string; by: string; where?: string; link?: string } }) {
  const [all, setAll] = useState(false);
  const [long, setLong] = useState(false);
  const words = useRef<HTMLQuoteElement>(null);
  useLayoutEffect(() => {
    const el = words.current;
    if (el && !all) setLong(el.scrollHeight > el.clientHeight + 1);
  }, [data.text, all]);
  const where = data.where?.trim();
  return (
    <figure className="w-full rounded-xl border-l-2 border-accent/50 bg-white/[0.03] px-3 py-2">
      <figcaption className="flex min-w-0 items-center gap-1 font-mono text-[10.5px] uppercase tracking-wider text-fg-3">
        <Quote className="size-3 shrink-0" aria-hidden />
        <span className="min-w-0 truncate">
          {data.by.trim()}
          {where && <> · {safeLink(data.link) ? <a href={data.link} className="hover:text-fg hover:underline" {...(/^https?:/i.test(data.link) ? { target: "_blank", rel: "noopener noreferrer" } : {})}>{where}</a> : where}</>}
        </span>
      </figcaption>
      <blockquote ref={words} className={`whitespace-pre-wrap text-[13px] text-fg-2 [overflow-wrap:anywhere] ${all ? "" : "line-clamp-6"}`}>
        {data.text.trim()}
      </blockquote>
      {long && !all && (
        <button type="button" className="msg-act -ml-2 mt-0.5" onClick={() => setAll(true)}>
          Show all
        </button>
      )}
    </figure>
  );
}

/** A table shows this many rows until Show all. */
const SHORT_ROWS = 10;

const plural = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;

/** A number as people write one in a table: 412, 1,204, 1.9%, -0.4, +0.2, $12. */
const NUMBER = /^[+\-−]?[$€£]?\d[\d,]*(\.\d+)?\s?%?$/;

/** The columns whose every filled cell is a number: they are right-aligned, in mono. */
function numericColumns(t: TableData): boolean[] {
  return t.columns.map((_, i) => {
    const cells = t.rows.map((r) => r[i]).filter((c) => c !== undefined && c !== "");
    return cells.length > 0 && cells.every((c) => typeof c === "number" || NUMBER.test(c.trim()));
  });
}

/** The `table` Component: a component-frame with a head line (title and row count), the column headers and the
 * rows. Wider than the frame, it scrolls sideways inside it; past 10 rows, Show all opens the rest in place. */
export function TableComponent({ data }: { data: TableData }) {
  const [all, setAll] = useState(false);
  const area = useRef<HTMLDivElement>(null);
  const title = data.title?.trim();
  const numeric = numericColumns(data);
  const rows = all ? data.rows : data.rows.slice(0, SHORT_ROWS);
  return (
    <div className="overflow-hidden rounded-2xl border border-line-strong bg-ink-900/80">
      {title && (
        <div className="flex items-center gap-2 border-b border-line px-4 py-2.5">
          <Table className="size-3.5 shrink-0 text-fg-3" aria-hidden />
          <span className="min-w-0 truncate text-[13px] font-medium text-fg">{title}</span>
          <span className="shrink-0 font-mono text-[11px] text-fg-3">{plural(data.rows.length, "row")}</span>
        </div>
      )}
      {data.rows.length === 0 ? (
        <p className="px-4 py-3.5 text-[13px] text-fg-3">No rows.</p>
      ) : (
        <div
          ref={area}
          className="overflow-x-auto focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent"
          tabIndex={0}
          role="region"
          aria-label={title || "Table"}
        >
          <table className="w-full border-collapse text-left">
            {title && <caption className="sr-only">{title}</caption>}
            <thead>
              <tr>
                {data.columns.map((c, i) => (
                  <th key={i} scope="col" className={`whitespace-nowrap px-4 py-2 font-mono text-[11px] font-normal text-fg-3 ${numeric[i] ? "text-right" : ""}`}>{c}</th>
                ))}
              </tr>
            </thead>
            <tbody>
              {rows.map((r, ri) => (
                <tr key={ri} className="border-t border-line">
                  {data.columns.map((_, i) => (
                    <td
                      key={i}
                      className={`px-4 py-2 align-top text-fg ${numeric[i] ? "whitespace-nowrap text-right font-mono text-[12px] tabular-nums" : "text-[13px]"}`}
                    >
                      {numeric[i] ? r[i] : <span className="block w-max max-w-[280px] [overflow-wrap:anywhere]">{r[i]}</span>}
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
      {!all && data.rows.length > SHORT_ROWS && (
        <button
          type="button"
          onClick={() => {
            // The button goes once the rows open: keep keyboard focus in the table, without moving the chat.
            area.current?.focus({ preventScroll: true });
            setAll(true);
          }}
          className="flex w-full items-center justify-center gap-1.5 border-t border-line px-4 py-2.5 text-[12.5px] leading-[1.45] text-fg-2 hover:text-fg focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent max-md:min-h-11"
        >
          <span>Show all {plural(data.rows.length, "row")}</span>
          <ChevronDown className="size-3.5" aria-hidden />
        </button>
      )}
    </div>
  );
}
