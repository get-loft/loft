import { useCallback, useEffect, useRef, useState, type HTMLAttributes, type Ref } from "react";
import { cx } from "../lib/format";
import { isTyping } from "../lib/shortcuts";
import { dragScroll, edgeOf, FADE_AFTER_MS, INSET, pushSquash, scrollSquash, thumbRect, type Edge, type Metrics, type Squash } from "../lib/scrollThumb";

// A scroll this soon after the user's wheel, key, touch or drag is theirs; others (the chat sticking to its end) are the
// app's, and neither show nor squash the thumb.
const USER_MS = 1000;
const SCROLL_KEYS = new Set(["ArrowUp", "ArrowDown", "PageUp", "PageDown", "Home", "End", " "]);

/** A main scroll area with its own `scroll-thumb` (#671): `frame` sizes the box (it's positioned), the scroller fills it
 *  and takes `className`, `ref` and the rest. */
export function ThumbScroll({ frame, className, ref, children, ...rest }: { frame: string; ref?: Ref<HTMLDivElement> } & HTMLAttributes<HTMLDivElement>) {
  const [el, setEl] = useState<HTMLDivElement | null>(null);
  const set = useCallback((n: HTMLDivElement | null) => {
    setEl(n);
    if (typeof ref === "function") ref(n);
    else if (ref) ref.current = n;
  }, [ref]);
  return (
    <div className={cx("relative", frame)}>
      <div ref={set} className={cx("own-scroll absolute inset-0 overflow-y-auto", className)} {...rest}>{children}</div>
      <ScrollThumb scroller={el} />
    </div>
  );
}

/**
 * The `scroll-thumb` over `scroller`, which hides its native bar (`own-scroll`) and sits in this thumb's positioned
 * parent. Desktop only: on a phone the thumb is hidden and the native bar shows. The scrolling stays native; the thumb
 * shows the position and visible share, shows while scrolling or with the pointer moving over the area, fades 1s after,
 * and can be dragged. Reaching the top or the end, or pushing on past it with a wheel, squashes it against that edge.
 * `ends`: its gap to the top and the end (wider in a rounded box, so the corners don't clip it).
 */
export function ScrollThumb({ scroller, ends = INSET }: { scroller: HTMLElement | null; ends?: number }) {
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const thumb = ref.current;
    if (!scroller || !thumb) return;
    const metrics = (): Metrics => ({ top: scroller.scrollTop, height: scroller.scrollHeight, view: scroller.clientHeight });
    let edge: Edge | null = edgeOf(metrics());
    let userAt = -Infinity;
    let wheelAt = -Infinity;
    let fade: ReturnType<typeof setTimeout> | undefined;
    let drag: { id: number; y: number; from: Metrics } | null = null;
    let over = false;

    const place = () => {
      const r = thumbRect(metrics(), ends);
      if (!r) {
        thumb.dataset.fits = "1";
        return;
      }
      delete thumb.dataset.fits;
      thumb.style.top = `${scroller.offsetTop + r.top}px`;
      thumb.style.height = `${r.height}px`;
    };
    const show = () => {
      place();
      thumb.dataset.shown = "1";
      clearTimeout(fade);
      fade = setTimeout(hide, FADE_AFTER_MS);
    };
    function hide() {
      if (drag || over) return;
      delete thumb!.dataset.shown;
    }
    const reduced = () => window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false;
    const squash = (s: Squash | null) => {
      if (!s) return;
      // Flatten at once against that edge, then spring back on the transition in index.css.
      thumb.style.transition = "opacity 200ms";
      thumb.style.transformOrigin = s.origin;
      thumb.style.transform = `scaleY(${s.scale})`;
      void thumb.offsetHeight;
      thumb.style.transition = "";
      thumb.style.transform = "";
    };
    const byUser = () => performance.now() - userAt < USER_MS;
    const mark = () => { userAt = performance.now(); };

    const onScroll = () => {
      const now = edgeOf(metrics());
      if (byUser()) {
        show();
        squash(scrollSquash(edge, now, reduced()));
      } else if (thumb.dataset.shown) place();
      edge = now;
    };
    const onWheel = (e: WheelEvent) => {
      mark();
      const t = performance.now();
      const gap = t - wheelAt;
      wheelAt = t;
      if (innerTakes(e.target, scroller, e.deltaY)) return;
      const at = edgeOf(metrics());
      const s = pushSquash(at, e.deltaY, gap, reduced());
      if (s) {
        show();
        squash(s);
      }
    };
    const onKey = (e: KeyboardEvent) => { if (SCROLL_KEYS.has(e.key) && !isTyping(e.target)) mark(); };
    const onDown = (e: PointerEvent) => { if (e.pointerType !== "mouse" || e.target === scroller) mark(); };

    const onThumbDown = (e: PointerEvent) => {
      if (e.button !== 0) return;
      e.preventDefault();
      thumb.setPointerCapture(e.pointerId);
      drag = { id: e.pointerId, y: e.clientY, from: metrics() };
      mark();
      show();
    };
    const onThumbMove = (e: PointerEvent) => {
      if (drag?.id === e.pointerId) {
        mark();
        scroller.scrollTop = dragScroll(drag.from, e.clientY - drag.y, ends);
      }
      show();
    };
    const onThumbUp = (e: PointerEvent) => {
      if (drag?.id !== e.pointerId) return;
      drag = null;
      show();
    };
    const onThumbOver = () => { over = true; show(); };
    const onThumbOut = () => { over = false; show(); };

    // No ResizeObserver in the tests' jsdom.
    const ro = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(() => { if (thumb.dataset.shown) place(); });
    ro?.observe(scroller);
    scroller.addEventListener("scroll", onScroll, { passive: true });
    scroller.addEventListener("wheel", onWheel, { passive: true });
    scroller.addEventListener("pointermove", show);
    scroller.addEventListener("pointerdown", onDown);
    scroller.addEventListener("touchstart", mark, { passive: true });
    window.addEventListener("keydown", onKey);
    thumb.addEventListener("pointerdown", onThumbDown);
    thumb.addEventListener("pointermove", onThumbMove);
    thumb.addEventListener("pointerup", onThumbUp);
    thumb.addEventListener("pointercancel", onThumbUp);
    thumb.addEventListener("pointerenter", onThumbOver);
    thumb.addEventListener("pointerleave", onThumbOut);
    return () => {
      clearTimeout(fade);
      ro?.disconnect();
      scroller.removeEventListener("scroll", onScroll);
      scroller.removeEventListener("wheel", onWheel);
      scroller.removeEventListener("pointermove", show);
      scroller.removeEventListener("pointerdown", onDown);
      scroller.removeEventListener("touchstart", mark);
      window.removeEventListener("keydown", onKey);
      thumb.removeEventListener("pointerdown", onThumbDown);
      thumb.removeEventListener("pointermove", onThumbMove);
      thumb.removeEventListener("pointerup", onThumbUp);
      thumb.removeEventListener("pointercancel", onThumbUp);
      thumb.removeEventListener("pointerenter", onThumbOver);
      thumb.removeEventListener("pointerleave", onThumbOut);
    };
  }, [scroller, ends]);

  return <div ref={ref} aria-hidden className="scroll-thumb max-md:hidden" />;
}

/** Whether a scroll area inside `scroller`, under the wheel, still scrolls that way itself (then the push isn't ours). */
function innerTakes(target: EventTarget | null, scroller: HTMLElement, dy: number): boolean {
  for (let n = target instanceof Element ? target : null; n && n !== scroller; n = n.parentElement) {
    if (n.scrollHeight <= n.clientHeight) continue;
    const y = getComputedStyle(n).overflowY;
    if (y !== "auto" && y !== "scroll") continue;
    if (dy < 0 ? n.scrollTop > 0 : n.scrollTop + n.clientHeight < n.scrollHeight - 1) return true;
  }
  return false;
}
