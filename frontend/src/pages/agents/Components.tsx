// The Components an agent placed in its reply with `show` (the message's meta.components), drawn under its text.
import { useRef, useState } from "react";
import { ChevronDown, Circle, CircleCheck, Image, ListChecks, Table } from "lucide-react";
import { ImageViewer } from "../../components/ImageViewer";
import { Meter } from "../../components/Meter";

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

type ChecklistData = { title?: string; items: { text: string; done: boolean }[] };

/** The checklist's data when the web can draw it. */
function checklistData(d: any): ChecklistData | null {
  if (!d || !Array.isArray(d.items) || !d.items.length) return null;
  if (!d.items.every((i: any) => i && typeof i.text === "string" && typeof i.done === "boolean")) return null;
  if (d.title !== undefined && typeof d.title !== "string") return null;
  return d;
}

type ImageData = { url: string; caption: string };

/** The image's data when the web can draw it: an https link, or the agent's upload Loft copied it into. */
function imageData(d: any): ImageData | null {
  if (!d || typeof d.caption !== "string" || typeof d.url !== "string") return null;
  return /^https:\/\//.test(d.url) || /^\/api\/agents\/[\w-]+\/uploads\/[\w-]+\.\w+$/.test(d.url) ? d : null;
}

/** Each Component the web draws, and whether its data can be drawn. */
const DRAWN: Record<string, (data: any) => boolean> = {
  table: (d) => tableData(d) !== null,
  checklist: (d) => checklistData(d) !== null,
  image: (d) => imageData(d) !== null,
};

/** Whether the web can draw this Component with its data (an image given by workspace path can only once Loft copied it). */
export const draws = (c: Placed) => !!DRAWN[c.name]?.(c.data);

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
export function MessageComponents({ list: placed, className }: { list: Placed[]; className?: string }) {
  const list = placed.filter(draws);
  if (!list.length) return null;
  return (
    <div className={`space-y-2 ${className ?? ""}`}>
      {list.map((c, i) =>
        c.name === "table" ? <TableComponent key={i} data={tableData(c.data)!} /> : c.name === "checklist" ? <ChecklistComponent key={i} data={checklistData(c.data)!} /> : c.name === "image" ? <ImageComponent key={i} data={imageData(c.data)!} /> : null,
      )}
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

/** The `checklist` Component: a component-frame whose head line (icon, title, "3 of 5 done") has a meter filled to
 * the share done, then the items. It shows state only: nothing in it is a control. */
export function ChecklistComponent({ data }: { data: ChecklistData }) {
  const title = data.title?.trim();
  const done = data.items.filter((i) => i.done).length;
  return (
    <div className="overflow-hidden rounded-2xl border border-line-strong bg-ink-900/80">
      <div className="border-b border-line">
        <div className="flex items-center gap-2 px-4 py-2.5">
          <ListChecks className="size-3.5 shrink-0 text-fg-3" aria-hidden />
          {title && <span className="min-w-0 truncate text-[13px] font-medium text-fg">{title}</span>}
          <span className="shrink-0 font-mono text-[11px] text-fg-3">
            {done} of {data.items.length} done
          </span>
        </div>
        {/* Decorative: the count says it. */}
        <div className="px-4 pb-2.5" aria-hidden>
          <Meter pct={(done / data.items.length) * 100} tone="bg-accent" />
        </div>
      </div>
      <ul className="py-1.5" aria-label={title || "Checklist"}>
        {data.items.map((item, i) => (
          <li key={i} className="flex items-start gap-2.5 px-4 py-[5px] text-[13.5px] leading-normal [overflow-wrap:anywhere]">
            {item.done ? (
              <CircleCheck className="mt-0.5 size-4 shrink-0 text-good" aria-hidden />
            ) : (
              <Circle className="mt-0.5 size-4 shrink-0 text-fg-3" aria-hidden />
            )}
            <span className={item.done ? "text-fg-2" : "text-fg"}>
              <span className="sr-only">{item.done ? "Done: " : "Not done: "}</span>
              {item.text}
            </span>
          </li>
        ))}
      </ul>
    </div>
  );
}

/** The `image` Component: the image in its own shape (no frame), at most 320px high and never wider than the column,
 * its caption under it. A click (or Enter) opens it in the ImageViewer. A skeleton holds its place while it loads;
 * if it can't load, a line box says so with its link. */
export function ImageComponent({ data }: { data: ImageData }) {
  const [state, setState] = useState<"loading" | "loaded" | "failed">("loading");
  const [open, setOpen] = useState(false);
  const caption = data.caption.trim();
  return (
    <figure>
      {state === "loading" && <div className="skeleton h-[200px] w-[320px] max-w-full rounded-xl" aria-hidden />}
      {state === "failed" ? (
        <div className="flex items-center gap-2 rounded-xl border border-line px-3 py-2.5 text-[12.5px] leading-[1.45] text-fg-2">
          <Image className="size-3.5 shrink-0 text-fg-3" aria-hidden />
          <span>Couldn't load this image.</span>
          <a href={data.url} target="_blank" rel="noopener noreferrer" className="text-accent underline underline-offset-2">Open its link</a>
        </div>
      ) : (
        <button
          type="button"
          onClick={() => setOpen(true)}
          aria-label={`Open image: ${caption}`}
          className={`${state === "loaded" ? "block" : "hidden"} max-w-full cursor-zoom-in rounded-xl focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent`}
        >
          <img
            src={data.url}
            alt={caption}
            onLoad={() => setState("loaded")}
            onError={() => setState("failed")}
            className="block max-h-[320px] max-w-full rounded-xl border border-line object-contain"
          />
        </button>
      )}
      <figcaption className="mt-1.5 text-[12.5px] leading-[1.45] text-fg-2">{caption}</figcaption>
      {open && <ImageViewer images={[{ src: data.url, caption }]} onClose={() => setOpen(false)} />}
    </figure>
  );
}
