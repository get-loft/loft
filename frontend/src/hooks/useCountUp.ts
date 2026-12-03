import { useEffect, useState } from "react";

const reducedMotion = () => typeof window !== "undefined" && !!window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;

/** `target` counted up from 0 in 0.7s (ease-out), in whole numbers unless `whole` is false; at once under reduced motion. */
export function useCountUp(target: number | null, whole = true): number | null {
  const [shown, setShown] = useState<number | null>(target === null || reducedMotion() ? target : 0);
  useEffect(() => {
    if (target === null || reducedMotion()) return setShown(target);
    const start = performance.now();
    let id = 0;
    const step = (t: number) => {
      const k = Math.min(1, (t - start) / 700);
      const v = target * (1 - (1 - k) ** 3);
      setShown(k < 1 ? (whole ? Math.round(v) : v) : target);
      if (k < 1) id = requestAnimationFrame(step);
    };
    id = requestAnimationFrame(step);
    return () => cancelAnimationFrame(id);
  }, [target, whole]);
  return shown;
}
