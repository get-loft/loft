import { useContext, useEffect } from "react";
import { UNSAFE_DataRouterContext, useBlocker } from "react-router";
import { ConfirmDialog } from "./Dialog";

/** While the LoftFlow editor has a draft (`when`), leaving the page asks first: a link, Back or a navigate in the app gets "Leave without saving?"
 *  (Esc keeps editing), a reload or a closed tab the browser's own prompt. */
export function LeaveGuard({ when }: { when: boolean }) {
  useEffect(() => {
    if (!when) return;
    const ask = (e: BeforeUnloadEvent) => e.preventDefault();
    window.addEventListener("beforeunload", ask);
    return () => window.removeEventListener("beforeunload", ask);
  }, [when]);
  // In-app navigation can only be held under a data router (the app's); a page drawn in a plain router doesn't ask.
  return useContext(UNSAFE_DataRouterContext) ? <Ask when={when} /> : null;
}

function Ask({ when }: { when: boolean }) {
  const blocker = useBlocker(({ currentLocation: a, nextLocation: b }) => when && (a.pathname !== b.pathname || a.search !== b.search));
  if (blocker.state !== "blocked") return null;
  return (
    <ConfirmDialog
      title="Leave without saving?"
      body="Your changes to the LoftFlow aren't saved."
      confirmLabel="Keep editing"
      cancelLabel="Discard changes"
      onConfirm={() => blocker.reset()}
      onClose={() => blocker.reset()}
      onCancel={() => blocker.proceed()}
    />
  );
}
