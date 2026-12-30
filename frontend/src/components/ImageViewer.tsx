import { useEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { ChevronLeft, ChevronRight, ImageOff, X } from "lucide-react";
import { useDialogKeys } from "./Dialog";
import { stepPreview } from "../lib/previews";
import { cx } from "../lib/format";

/** `page`, when set, is shown in place of the image at `src`: an HTML preview drawn by its caller at `width`, shrunk
 * by the scale it's given when the window is narrower. */
export type ViewerImage = { src: string; caption: string; page?: (scale: number) => ReactNode; width?: number };

/** Beside a page: the 16px gutters and its box's hairlines. */
const PAGE_GUTTER = 34;

/** The window's width, kept up to date. */
function useWindowWidth() {
  const [w, setW] = useState(() => window.innerWidth);
  useEffect(() => {
    const on = () => setW(window.innerWidth);
    window.addEventListener("resize", on);
    return () => window.removeEventListener("resize", on);
  }, []);
  return w;
}

/**
 * Images full screen, one at a time: Esc, the close button or a tap beside the image closes it, and with several the
 * arrows (buttons or keys) flip through them. On document.body, so no transformed ancestor traps its fixed overlay.
 */
export function ImageViewer({ images, start = 0, onClose }: { images: ViewerImage[]; start?: number; onClose: () => void }) {
  const box = useRef<HTMLDivElement>(null);
  useDialogKeys(box, onClose);
  const [at, setAt] = useState(start);
  const [broken, setBroken] = useState<string | null>(null);
  const n = images.length;
  const img = images[Math.min(at, n - 1)];
  const windowWidth = useWindowWidth();

  useEffect(() => {
    if (n < 2) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
        e.preventDefault();
        setAt((i) => stepPreview(i, e.key === "ArrowLeft" ? -1 : 1, n));
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [n]);

  if (!img) return null;
  const flip = (by: number) => setAt((i) => stepPreview(i, by, n));
  // A page fills the window's width and is read to its edges: its arrows go in the top bar, not over it.
  const page = !!img.page;
  // A page wider than the window is shrunk to fit it, and the mark says by how much.
  const scale = img.width ? Math.min(1, (windowWidth - PAGE_GUTTER) / img.width) : 1;
  const arrow = (by: number, top: boolean) => (
    <button
      className={cx("grid shrink-0 place-items-center rounded-full text-fg-2 hover:text-fg", top ? "size-8 bg-white/10" : cx("absolute size-10 bg-black/60", by < 0 ? "left-3" : "right-3"))}
      onClick={() => flip(by)}
      aria-label={by < 0 ? "Previous image" : "Next image"}
    >
      {by < 0 ? <ChevronLeft className={top ? "size-4" : "size-5"} /> : <ChevronRight className={top ? "size-4" : "size-5"} />}
    </button>
  );
  return createPortal(
    <div ref={box} tabIndex={-1} role="dialog" aria-modal="true" aria-label={img.caption} className="fixed inset-0 z-[60] flex flex-col bg-black/95 outline-none backdrop-blur-sm">
      <div className="flex items-center gap-3 px-4 py-3">
        <span className={cx("min-w-0 flex-1 text-[13px] text-fg-2", page ? "[overflow-wrap:anywhere]" : "truncate")}>
          {img.caption}
          {n > 1 && <span className="ml-2 font-mono text-[11px] text-fg-3">{at + 1} / {n}</span>}
          {page && img.width && (
            <span className="ml-2 font-mono text-[11px] text-fg-3" data-width-mark>
              {img.width} wide{scale < 1 ? ` · shown at ${Math.round(scale * 100)}%` : ""}
            </span>
          )}
        </span>
        {page && n > 1 && (
          <>
            {arrow(-1, true)}
            {arrow(1, true)}
          </>
        )}
        <button className="grid size-8 shrink-0 place-items-center rounded-full bg-white/10 text-fg-2 hover:text-fg" onClick={onClose} aria-label="Close" title="Close (Esc)">
          <X className="size-4" />
        </button>
      </div>
      <div className="relative flex min-h-0 flex-1 items-center justify-center px-4 pb-4" onClick={(e) => e.target === e.currentTarget && onClose()}>
        {img.page ? (
          <div key={img.src} className="max-h-full max-w-full animate-rise overflow-auto rounded-lg border border-line bg-ink-900">
            {img.page(scale)}
          </div>
        ) : broken === img.src ? (
          <div className="flex flex-col items-center gap-2 text-[13px] text-fg-3">
            <ImageOff className="size-6" /> This image is no longer available
          </div>
        ) : (
          <img key={img.src} src={img.src} alt={img.caption} onError={() => setBroken(img.src)} className="max-h-full max-w-full animate-rise rounded-lg object-contain" />
        )}
        {!page && n > 1 && (
          <>
            {arrow(-1, false)}
            {arrow(1, false)}
          </>
        )}
      </div>
    </div>,
    document.body,
  );
}
