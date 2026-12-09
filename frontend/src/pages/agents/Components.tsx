// The Components an agent placed in its reply with `show` (the message's meta.components), drawn under its text.
import { useRef, useState } from "react";
import { ChevronDown, Table } from "lucide-react";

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

/** Each Component the web draws, and whether its data can be drawn. */
const DRAWN: Record<string, (data: any) => boolean> = {
  table: (d) => tableData(d) !== null,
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

/** The Components of a reply, in the order the agent placed them, 8px apart. */
export function MessageComponents({ list, className }: { list: Placed[]; className?: string }) {
  if (!list.length) return null;
  return (
    <div className={`space-y-2 ${className ?? ""}`}>
      {list.map((c, i) => (c.name === "table" ? <TableComponent key={i} data={tableData(c.data)!} /> : null))}
    </div>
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
