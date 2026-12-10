// A grill question's or option's HTML mockup (#1176): the Designer's page, fetched from its uploads as text and drawn
// in the html Component's sealed frame (ADR 0010), laid out at the width it was designed at.
import { useEffect, useRef, useState } from "react";
import { ImageOff, Maximize2 } from "lucide-react";
import { cx } from "../../lib/format";
import { SealedFrame } from "./HtmlComponent";

/** The page's text: null while it loads, false once it's gone (the chat history was cleared). */
function usePageText(src: string) {
  const [text, setText] = useState<string | false | null>(null);
  useEffect(() => {
    let live = true;
    setText(null);
    fetch(src)
      .then((r) => (r.ok ? r.text() : Promise.reject(new Error(r.statusText))))
      .then(
        (t) => live && setText(t),
        () => live && setText(false),
      );
    return () => {
      live = false;
    };
  }, [src]);
  return text;
}

/**
 * The page as a thumbnail on a `{colors.ink-900}` box: laid out at `width` and scaled down to the box's width, never
 * up (a narrower page sits centred at its size). With `cut` the box is as tall as the scaled page up to it, and a page
 * cut there fades over its last 88px with Open full; without, `className` sets its height. It's only looked at here:
 * a button over it opens the viewer. A skeleton fills the box while it loads; hidden once its file is gone.
 */
export function HtmlThumb({ src, width, label, onOpen, className, cut }: { src: string; width: number; label: string; onOpen: () => void; className?: string; cut?: number }) {
  const text = usePageText(src);
  const box = useRef<HTMLDivElement>(null);
  const [fit, setFit] = useState(0);
  const [height, setHeight] = useState<number | null>(null);
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const measure = () => setFit(el.clientWidth);
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, [text]);
  if (text === false) return null;
  const scale = Math.min(1, fit / width);
  const tall = height === null ? null : Math.round(height * scale);
  const faded = cut !== undefined && tall !== null && tall > cut;
  return (
    <div ref={box} className={cx("relative overflow-hidden bg-ink-900", className)} style={cut === undefined ? undefined : { height: Math.min(cut, tall ?? 240) }} data-html-preview>
      {text !== null && fit > 0 && (
        <div inert className="pointer-events-none absolute top-0 origin-top-left" style={{ left: (fit - width * scale) / 2, width, transform: `scale(${scale})` }}>
          <SealedFrame html={text} title={label} onHeight={setHeight} />
        </div>
      )}
      {(text === null || height === null) && <div className="skeleton absolute inset-0" data-skeleton />}
      <button type="button" onClick={onOpen} aria-label={label} title={label} className="absolute inset-0 block" />
      {faded && (
        <div className="pointer-events-none absolute inset-x-0 bottom-0 flex h-[88px] items-center justify-center bg-gradient-to-b from-transparent to-ink-900" data-fade>
          <button type="button" className="btn pointer-events-auto" onClick={onOpen}>
            <Maximize2 className="size-3.5" aria-hidden />
            Open full
          </button>
        </div>
      )}
    </div>
  );
}

/** The page at its real width for the full-screen viewer, which scrolls it down; at `scale` below 1 it's shrunk to
 * fit a narrower window, never scrolling sideways. Live: hover, focus and scripts work. */
export function HtmlFull({ src, width, title, scale = 1 }: { src: string; width: number; title: string; scale?: number }) {
  const text = usePageText(src);
  const [height, setHeight] = useState<number | null>(null);
  if (text === false)
    return (
      <div className="flex flex-col items-center gap-2 p-6 text-[13px] text-fg-3">
        <ImageOff className="size-6" /> This preview is no longer available
      </div>
    );
  return (
    <div className="overflow-hidden" style={{ width: width * scale, height: height === null ? undefined : height * scale }} data-html-full>
      {text === null ? (
        <div className="p-4">
          <div className="skeleton h-[120px] rounded-lg" data-skeleton />
        </div>
      ) : (
        <div className="origin-top-left" style={{ width, transform: `scale(${scale})` }}>
          <SealedFrame html={text} title={title} onHeight={setHeight} />
        </div>
      )}
    </div>
  );
}
