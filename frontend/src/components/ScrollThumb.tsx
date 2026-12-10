import { useCallback, useEffect, useRef, useState, type HTMLAttributes, type Ref } from "react";
import { cx } from "../lib/format";
import { isTyping } from "../lib/shortcuts";
import { BAND_AT_REST, bandAtRest, bandShift, bandStep, bandThumb, dragOver, dragScroll, edgeOf, FADE_AFTER_MS, INSET, pushesOn, thumbRect, wheelPx, type Band, type Edge, type Metrics } from "../lib/scrollThumb";

// A scroll this soon after the user's wheel, key, touch or drag is theirs; others (the chat sticking to its end) are the
// app's, and don't show the thumb.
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
 * and can be dragged. Pushing on past the top or the end (wheel, trackpad or dragging it) is a rubber band (#675): the
 * thumb shortens against that edge and the scroller's content yields (`data-band`, index.css), both following the push
 * frame by frame and coming back as it eases off. Keys and the app's own scrolls never do it, nor phones or reduced
 * motion. `ends`: its gap to the top and the end (wider in a rounded box, so the corners don't clip it).
 */
export function ScrollThumb({ scroller, ends = INSET }: { scroller: HTMLElement | null; ends?: number }) {
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const thumb = ref.current;
    if (!scroller || !thumb) return;
    // The rubber band, its edge, its frame loop (running only while something moves it) and this frame's input.
    let band: Band = BAND_AT_REST;
    let bandEdge: Edge = "end";
    let frame = 0;
    let frameAt = 0;
    let push = 0;
    let dragPast = 0;
    // The yielded content can stretch or shrink the scroll height (a positioned layer that sets it, like the Home's
    // backdrop, moves too); while it's out, the thumb keeps the height from before and `--band-floor` holds it there, so
    // the browser doesn't pull the scroll back and undo the yield.
    let restHeight = scroller.scrollHeight;
    const metrics = (): Metrics => {
      if (!scroller.dataset.band) restHeight = scroller.scrollHeight;
      return { top: scroller.scrollTop, height: restHeight, view: scroller.clientHeight };
    };
    // The scroll position as of the last scroll event or wheel: Chrome scrolls a passive wheel before its handler runs,
    // so the one that reaches the edge already reads it there, and only the next ones push on past it.
    let seenTop = scroller.scrollTop;
    let userAt = -Infinity;
    let fade: ReturnType<typeof setTimeout> | undefined;
    let drag: { id: number; y: number; from: Metrics } | null = null;
    let over = false;

    // How far the scroll itself went past the limit (Safari's own bounce), toward the edge it went past.
    const bounce = (m: Metrics): { px: number; edge: Edge } | null => {
      if (m.top < 0) return { px: -m.top, edge: "top" };
      const past = m.top - (m.height - m.view);
      return past > 0 && m.height > m.view ? { px: past, edge: "end" } : null;
    };
    const place = () => {
      const m = metrics();
      const rest = thumbRect(m, ends);
      if (!rest) {
        thumb.dataset.fits = "1";
        return;
      }
      delete thumb.dataset.fits;
      const r = band.n > 0 ? bandThumb(rest, band.n, bandEdge) : rest;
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
    const desktop = () => window.matchMedia?.("(min-width: 48rem)").matches ?? true;
    const banding = () => desktop() && !reduced();

    // One frame of the band, then the next while anything still moves it.
    const tick = () => {
      frame = 0;
      const t = performance.now();
      const b = bounce(metrics());
      if (b) bandEdge = b.edge;
      band = bandStep(band, Math.min(t - frameAt, 100), { push, drag: dragPast, over: b?.px ?? 0 });
      frameAt = t;
      push = 0;
      if ((bandAtRest(band) && !dragPast) || !banding()) {
        band = BAND_AT_REST;
        delete scroller.dataset.band;
        scroller.style.removeProperty("--band");
      } else {
        const shift = bandShift(band.n, bandEdge, b?.px ?? 0);
        if (shift) {
          scroller.style.setProperty("--band-floor", `${restHeight}px`);
          scroller.style.setProperty("--band", `${shift}px`);
          scroller.dataset.band = "1";
        } else {
          delete scroller.dataset.band;
          scroller.style.removeProperty("--band");
        }
        frame = requestAnimationFrame(tick);
      }
      place();
    };
    const kick = () => {
      if (frame) return;
      // As if a frame had passed, so the first one already moves.
      frameAt = performance.now() - 1000 / 60;
      frame = requestAnimationFrame(tick);
    };
    const byUser = () => performance.now() - userAt < USER_MS;
    const mark = () => { userAt = performance.now(); };

    const onScroll = () => {
      seenTop = scroller.scrollTop;
      if (byUser()) {
        show();
        // Safari's own bounce counts as a push too.
        if (banding() && bounce(metrics())) kick();
      } else if (thumb.dataset.shown) place();
    };
    const onWheel = (e: WheelEvent) => {
      mark();
      if (innerTakes(e.target, scroller, e.deltaY) || !banding()) return;
      const m = metrics();
      const dy = wheelPx(e, m.view);
      // While the band is out, pushing on toward its edge keeps it going, whatever the yielded content does to the height.
      const out = band.n > 0 && pushesOn(bandEdge, dy) ? bandEdge : null;
      const at = out ?? edgeOf(m);
      const was = out ?? edgeOf({ ...m, top: seenTop });
      seenTop = m.top;
      if (!pushesOn(at, dy) || was !== at) return;
      push += Math.abs(dy);
      bandEdge = at!;
      show();
      kick();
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
        const dy = e.clientY - drag.y;
        scroller.scrollTop = dragScroll(drag.from, dy, ends);
        // Past the top or the end, the band follows how far the pointer went past it.
        dragPast = banding() ? dragOver(drag.from, dy, ends) : 0;
        if (dragPast) {
          bandEdge = dragPast < 0 ? "top" : "end";
          kick();
        }
      }
      show();
    };
    const onThumbUp = (e: PointerEvent) => {
      if (drag?.id !== e.pointerId) return;
      drag = null;
      dragPast = 0;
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
      if (frame) cancelAnimationFrame(frame);
      delete scroller.dataset.band;
      scroller.style.removeProperty("--band");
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

/** Whether a scroll area inside `scroller`, under the wheel, still scrolls that way itself, or the wheel is over a dialog
 *  opened inside it (then the push isn't ours). */
function innerTakes(target: EventTarget | null, scroller: HTMLElement, dy: number): boolean {
  for (let n = target instanceof Element ? target : null; n && n !== scroller; n = n.parentElement) {
    if (n.getAttribute("role") === "dialog") return true;
    if (n.scrollHeight <= n.clientHeight) continue;
    const y = getComputedStyle(n).overflowY;
    if (y !== "auto" && y !== "scroll") continue;
    if (dy < 0 ? n.scrollTop > 0 : n.scrollTop + n.clientHeight < n.scrollHeight - 1) return true;
  }
  return false;
}
