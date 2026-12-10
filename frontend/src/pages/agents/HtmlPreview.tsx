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
 * The page as a thumbnail: laid out at `width` and scaled down to the box's width, never wider than `width`. With
 * `maxHeight` the box is as tall as the scaled page up to it; without, `className` sets its height. It's only looked
 * at here: a button over it opens the viewer. Hidden once its file is gone.
 */
export function HtmlThumb({ src, width, label, onOpen, className, maxHeight }: { src: string; width: number; label: string; onOpen: () => void; className?: string; maxHeight?: number }) {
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
  const style = maxHeight ? { maxWidth: width, height: Math.min(maxHeight, Math.round((height ?? 240) * scale)) } : undefined;
  return (
    <div ref={box} className={cx("relative overflow-hidden bg-ink-950", className)} style={style} data-html-preview>
      {text !== null && fit > 0 && (
        <div inert className="pointer-events-none absolute top-0 left-0 origin-top-left" style={{ width, transform: `scale(${scale})` }}>
          <SealedFrame html={text} title={label} onHeight={setHeight} />
        </div>
      )}
      <button type="button" onClick={onOpen} aria-label={label} title={label} className="absolute inset-0 block">
        <Maximize2 className="absolute right-1 bottom-1 size-3.5 text-white opacity-80 drop-shadow" aria-hidden />
      </button>
    </div>
  );
}

/** The page at its real width, for the full-screen viewer, which scrolls it. */
export function HtmlFull({ src, width, title }: { src: string; width: number; title: string }) {
  const text = usePageText(src);
  if (text === false)
    return (
      <div className="flex flex-col items-center gap-2 p-6 text-[13px] text-fg-3">
        <ImageOff className="size-6" /> This preview is no longer available
      </div>
    );
  return (
    <div style={{ width }} data-html-full>
      {text === null ? (
        <div className="p-4">
          <div className="skeleton h-[120px] rounded-lg" data-skeleton />
        </div>
      ) : (
        <SealedFrame html={text} title={title} />
      )}
    </div>
  );
}
