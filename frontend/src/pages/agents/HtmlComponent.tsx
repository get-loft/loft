// The `html` Component (ADR 0010): the agent's own HTML, styles and scripts in a sandboxed frame without same-origin,
// so it can't read Loft's page, cookies or storage, or call Loft's API. It may load from the web.
import { useEffect, useRef, useState } from "react";
import { AppWindow, Maximize2, X } from "lucide-react";
import { Dialog } from "../../components/Dialog";
import theme from "../../index.css?raw";
import { ComponentFrame } from "./ComponentFrame";

export type HtmlData = { title?: string; html: string; text: string };

/** The html Component's data when the web can draw it. */
export function htmlData(d: any): HtmlData | null {
  if (!d || typeof d.html !== "string" || typeof d.text !== "string") return null;
  if (d.title !== undefined && typeof d.title !== "string") return null;
  return d;
}

/** Scripts only: no same-origin, no top navigation, no popups, no forms. Loosening it needs a new ADR. */
export const SANDBOX = "allow-scripts";

/** Loft's tokens as the web names them (--color-*, --font-sans, --font-mono), read from index.css's @theme. */
const TOKENS = (theme.match(/@theme\s*\{([\s\S]*?)\n\}/)?.[1] ?? "")
  .split("\n")
  .map((l) => l.trim())
  .filter((l) => /^--(color-[\w-]+|font-sans|font-mono):/.test(l))
  .join("");

const FONTS = "https://fonts.googleapis.com/css2?family=Geist:wght@300..700&family=Geist+Mono:wght@400..600&display=swap";

/** Inside the frame: tell Loft the content's height whenever it changes. */
const REPORT = `(()=>{const r=document.documentElement,s=()=>parent.postMessage({height:Math.ceil(r.getBoundingClientRect().height)},"*");new ResizeObserver(s).observe(r);addEventListener("load",s);s()})()`;

/** The frame's page: the tokens and a plain base first, so the agent's own styles win over them. Dark like Loft's
 * page: a frame whose color-scheme differs from its parent's is painted on an opaque white backdrop. */
export function frameDoc(html: string) {
  return `<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><link rel="stylesheet" href="${FONTS}"><style>:root{${TOKENS}color-scheme:dark}html,body{margin:0;background:transparent;color:var(--color-fg);font:14px/1.5 var(--font-sans)}</style><script>${REPORT}</script></head><body>${html}</body></html>`;
}

/** The frame's limit in the chat: 70% of the window's height, 560px at most. */
const limit = () => Math.min(560, Math.round(window.innerHeight * 0.7));
/** The tallest a frame grows: content sized with vh grows with the frame it sizes, until here. */
const MAX_HEIGHT = 20_000;
/** Without a height after this long, the frame shows at 240px. */
const WAIT_MS = 2000;

/** The sealed frame at the height its content reports (48px to MAX_HEIGHT), shown up to `cap`; a skeleton until it
 * reports. `onHeight` gets that height. */
export function SealedFrame({ html, title, cap, onTaller, onHeight }: { html: string; title: string; cap?: number; onTaller?: (taller: boolean) => void; onHeight?: (height: number) => void }) {
  const ref = useRef<HTMLIFrameElement>(null);
  const [height, setHeight] = useState<number | null>(null);
  useEffect(() => {
    // Only the frame's own messages, and only a height: nothing else in them is read.
    const on = (e: MessageEvent) => {
      const h = e.data?.height;
      if (e.source === ref.current?.contentWindow && typeof h === "number" && Number.isFinite(h)) setHeight(Math.max(48, Math.min(h, MAX_HEIGHT)));
    };
    window.addEventListener("message", on);
    const t = setTimeout(() => setHeight((h) => h ?? 240), WAIT_MS);
    return () => {
      window.removeEventListener("message", on);
      clearTimeout(t);
    };
  }, []);
  const taller = cap !== undefined && height !== null && height > cap;
  useEffect(() => onTaller?.(taller), [taller, onTaller]);
  useEffect(() => {
    if (height !== null) onHeight?.(height);
  }, [height, onHeight]);
  return (
    <div className="relative overflow-hidden" style={height === null ? undefined : { height: taller ? cap : height }}>
      {height === null && (
        <div className="p-4">
          <div className="skeleton h-[120px] rounded-lg" data-skeleton />
        </div>
      )}
      <iframe
        ref={ref}
        title={title}
        sandbox={SANDBOX}
        srcDoc={frameDoc(html)}
        className={height === null ? "absolute inset-x-0 top-0 h-0 w-full border-0 opacity-0" : "block w-full border-0"}
        style={height === null ? undefined : { height }}
        tabIndex={height === null ? -1 : undefined}
      />
    </div>
  );
}

/** The `html` Component: a component-frame whose head line names it as the agent's HTML, with Open full; the sealed
 * frame under it, cut and faded at the limit. Open full shows the whole frame in a page Dialog. */
export function HtmlComponent({ data, from }: { data: HtmlData; from?: string }) {
  const [full, setFull] = useState(false);
  const [taller, setTaller] = useState(false);
  const title = data.title?.trim();
  const name = title || "HTML";
  const frameTitle = `${name}, HTML${from ? ` from ${from}` : ""}`;
  const [cap] = useState(limit);
  return (
    <ComponentFrame>
      <div className="flex items-center gap-2 border-b border-line py-1.5 pr-2 pl-4">
        <AppWindow className="size-3.5 shrink-0 text-fg-3" aria-hidden />
        <span className="min-w-0 truncate text-[13px] font-medium text-fg">{name}</span>
        {title && <span className="shrink-0 font-mono text-[11px] text-fg-3">HTML</span>}
        <button type="button" className="msg-act ml-auto shrink-0" onClick={() => setFull(true)}>
          <Maximize2 className="size-3.5" aria-hidden />
          Open full
        </button>
      </div>
      <div className="relative bg-ink-900">
        <SealedFrame html={data.html} title={frameTitle} cap={cap} onTaller={setTaller} />
        {taller && (
          <div className="absolute inset-x-0 bottom-0 flex h-[88px] items-center justify-center bg-gradient-to-b from-transparent to-ink-900" data-fade>
            <button type="button" className="btn" onClick={() => setFull(true)}>
              <Maximize2 className="size-3.5" aria-hidden />
              Open full
            </button>
          </div>
        )}
      </div>
      {full && (
        <Dialog title={frameTitle} size="page" onClose={() => setFull(false)} className="flex flex-col">
          <div className="flex shrink-0 items-center gap-2 border-b border-line py-3 pr-3 pl-4">
            <h2 className="min-w-0 truncate text-[16px] font-medium tracking-[-0.01em] text-fg">{name}</h2>
            <span className="chip shrink-0">HTML</span>
            <button type="button" className="btn-ghost hit-44 ml-auto shrink-0 px-1.5" aria-label="Close" onClick={() => setFull(false)}>
              <X className="size-4" aria-hidden />
            </button>
          </div>
          <div className="flex-1 bg-ink-900">
            <SealedFrame html={data.html} title={frameTitle} />
          </div>
        </Dialog>
      )}
    </ComponentFrame>
  );
}
