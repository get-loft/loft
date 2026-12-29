import { createContext, useContext, useId, useMemo, useState, type ReactNode } from "react";
import { AlertTriangle, ChevronRight, GitMerge, GitPullRequest } from "lucide-react";
import { api, type PullRequest } from "../../lib/api";
import { cx } from "../../lib/format";
import { mergeOrder, namedPrs, refLabel, type MergeRow } from "../../lib/prRefs";
import { isOpen, mergeability, type Tone } from "../../lib/mergeability";
import { relTime } from "../../lib/time";
import { useAction } from "../../lib/useAction";
import { ActionButton } from "../../components/ActionButton";
import { Callout } from "../../components/Callout";
import { ComponentFrame } from "./ComponentFrame";
import { METHOD_LABEL } from "../../lib/needsYou";
import { Checks, MetaLine, PullRequestCard, StateBadge, Verdicts, WorkflowsCallout, mergeButtonTone, mergeMethod, mergeTitle, useCatchUp } from "./PullRequestCard";

/** Every tracked pull request, live, for the messages that name them. */
export const PrsContext = createContext<PullRequest[]>([]);

/** `owner/repo#N`, lowercase: one pull request whichever agent tracks it. */
export const prKey = (slug: string, number: number) => `${slug.toLowerCase()}#${number}`;

/** The cards for the tracked pull requests `text` names (see namedPrs); nothing when it names none. `skip`: the keys
 *  (prKey) of the ones the message already places with `show`. */
export function MessagePrs({ text, project, skip = [], className }: { text: string; project: string; skip?: string[]; className?: string }) {
  const all = useContext(PrsContext);
  // Keyed by the keys themselves: the caller builds a new `skip` array on every render.
  const skipped = skip.join(" ");
  const prs = useMemo(() => {
    const keys = new Set(skipped.split(" "));
    return namedPrs(text, project.trim(), all).filter((p) => !keys.has(prKey(p.slug, p.number)));
  }, [text, project, all, skipped]);
  return prs.length ? <div className={className}><TaggedPrs prs={prs} project={project.trim()} /></div> : null;
}

/** The pull requests a message names: one PR's full card, or several as one merge-order card. */
export function TaggedPrs({ prs, project }: { prs: PullRequest[]; project: string }) {
  const doneId = useId();
  if (!prs.length) return null;
  if (prs.length === 1) return <PullRequestCard pr={prs[0]} />;
  const rows = mergeOrder(prs);
  const open = rows.filter((r) => isOpen(r.pr));
  const done = rows.filter((r) => !isOpen(r.pr));
  const row = (r: MergeRow, i?: number) => <Row key={r.pr.id} row={r} position={i === undefined ? null : i + 1} label={refLabel(r.pr, prs, project)} />;
  return (
    <PrsFrame count={prs.length}>
      {open.map((r, i) => row(r, i))}
      {open.length > 0 && done.length > 0 ? (
        <div role="group" aria-labelledby={doneId}>
          <div id={doneId} className="eyebrow px-4 pt-2.5">Merged and closed</div>
          <div className="divide-y divide-line">{done.map((r) => row(r))}</div>
        </div>
      ) : done.map((r) => row(r))}
    </PrsFrame>
  );
}

/** The list card of pull requests: a component-frame, head "Pull requests" with the count, then its rows. */
export function PrsFrame({ count, children }: { count: number; children: ReactNode }) {
  return (
    <ComponentFrame>
      <div className="flex items-center gap-2 px-4 py-2.5 text-[13px] font-medium">
        <GitPullRequest className="size-3.5 text-fg-3" /> Pull requests
        <span className="font-mono text-[11px] font-normal text-fg-3">{count}</span>
      </div>
      <div className="divide-y divide-line border-t border-line">{children}</div>
    </ComponentFrame>
  );
}

// Line 2's label: fg-2 when it only waits, else in its tone.
const LABEL_TONE: Record<Tone, string> = { good: "text-good", warn: "text-warn", bad: "text-bad", muted: "text-fg-2", merged: "text-merged" };

/** "1st", "2nd", "3rd", "11th". */
function ordinal(n: number) {
  const s = n % 100 >= 11 && n % 100 <= 13 ? "th" : ({ 1: "st", 2: "nd", 3: "rd" } as Record<number, string>)[n % 10] ?? "th";
  return `${n}${s}`;
}

/**
 * One PR of the merge order: its position (open ones), title and, when open, what holds it, checks, verdicts and
 * Merge. Opening it adds only what the row doesn't show. `numbered: false`: a list in the agent's order, with no
 * position column.
 */
export function Row({ row: { pr, after }, position, label, numbered = true }: { row: MergeRow; position: number | null; label: string; numbered?: boolean }) {
  const indent = numbered ? "pl-11" : "pl-[22px]";
  const [open, setOpen] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const merging = useAction();
  const m = mergeability(pr, after);
  const method = mergeMethod(pr);
  const live = isOpen(pr);
  useCatchUp(pr);

  const merge = () => merging.run(async () => {
    await api.mergePullRequest(pr.id, pr.head_sha);
    setConfirming(false);
  });

  const detail = !live ? null : m.icon === "ready"
    ? `No conflicts with ${pr.base_ref || "the base branch"}. ${METHOD_LABEL[method] ?? method} is this project's merge method.`
    : m.detail;

  return (
    <div className="px-4 py-2.5">
      <div className="flex min-w-0 items-center gap-2">
        <button
          className="flex shrink-0 items-center gap-2 text-left"
          onClick={() => setOpen((o) => !o)}
          aria-expanded={open}
          aria-label={`${open ? "Hide" : "Show"} pull request ${label}${position ? `, ${ordinal(position)} to merge` : ""}`}
        >
          {numbered && <span className="w-3.5 shrink-0 text-right font-mono text-[11px] tabular-nums text-fg-2">{position}</span>}
          <ChevronRight className={cx("size-3.5 shrink-0 text-fg-3 transition", open && "rotate-90")} />
          <span className="shrink-0"><StateBadge pr={pr} /></span>
        </button>
        {/* #1159: `#number title` is the link to the pull request. */}
        <a href={pr.url} target="_blank" rel="noopener noreferrer" className="flex min-w-0 items-center gap-2 hover:underline">
          <span className={cx("shrink-0 font-mono text-[11px]", live ? "text-fg-3" : "text-fg-2")}>{label}</span>
          {/* The space keeps the link's name "#12 Title" for a screen reader; the gap only spaces it visually. */}
          {pr.title && <>{" "}<span className={cx("min-w-0 truncate text-[13px]", !live && "text-fg-2")}>{pr.title}</span></>}
        </a>
      </div>
      {live && (
        <div className={cx("mt-1.5 flex flex-wrap items-center gap-2.5", indent)}>
          {after && m.icon !== "stacked" && <span className="text-[12.5px] text-fg-2">After #{after}</span>}
          {m.icon !== "ready" && <span className={cx("text-[12.5px]", LABEL_TONE[m.tone])}>{m.label}</span>}
          <Checks checks={pr.checks} />
          <Verdicts labels={pr.labels} />
          {confirming ? (
            <span className="ml-auto flex items-center gap-1.5">
              <button className="btn-ghost" onClick={() => setConfirming(false)} disabled={merging.busy}>Cancel</button>
              <ActionButton
                variant="bare"
                className="gap-1.5 rounded-full bg-merged px-3 py-1 text-[12.5px] font-medium text-ink-950 transition hover:brightness-110"
                onClick={merge}
                pending={merging.busy}
                pendingLabel="Merging…"
                aria-label={`Confirm ${method} of ${label}`}
                icon={<GitMerge className="size-3.5" />}
              >
                Confirm {method}
              </ActionButton>
            </span>
          ) : (
            <button
              className={cx("ml-auto inline-flex h-[26px] items-center gap-1.5 rounded-full px-3 text-[12.5px] font-medium transition", mergeButtonTone(m.icon))}
              onClick={() => setConfirming(true)}
              disabled={!m.canMerge}
              title={m.canMerge ? mergeTitle(pr) : m.label}
              aria-label={`Merge ${label}`}
            >
              <GitMerge className="size-3.5" /> Merge
            </button>
          )}
        </div>
      )}
      {merging.error && <div className={cx("mt-1 text-[11.5px] text-bad", indent)}>{merging.error}</div>}
      {open && (
        <div className={cx("mt-2.5 space-y-1.5 border-t border-dashed border-line pt-2.5", numbered ? "sm:ml-11" : "sm:ml-[22px]")}>
          {pr.state === "merged" && (
            <div className="font-mono text-[11px] text-merged">
              Merged{pr.merged_by && ` by ${pr.merged_by}`}{pr.merged_at && ` · ${relTime(pr.merged_at)}`}
            </div>
          )}
          {pr.state === "closed" && pr.closed_at && <div className="font-mono text-[11px] text-fg-2">Closed {relTime(pr.closed_at)}</div>}
          <MetaLine pr={pr} wrap />
          {detail && <div className="text-[11.5px] text-fg-3">{detail}</div>}
          {live && pr.changes_workflows && <WorkflowsCallout />}
          {pr.error && <Callout tone="bad" icon={<AlertTriangle />}>{pr.error}</Callout>}
        </div>
      )}
    </div>
  );
}
