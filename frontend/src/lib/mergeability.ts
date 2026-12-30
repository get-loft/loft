import type { PullRequest } from "./api";
import { relTime } from "./time.ts";

export type Tone = "good" | "warn" | "bad" | "muted" | "merged";
export type MergeIcon = "merged" | "closed" | "draft" | "conflict" | "checking" | "stacked" | "changes" | "waiting" | "blocked" | "warn" | "ready";

// The role each verdict kind is waited on as, in the cards' words.
const ROLE: Record<string, string> = { tests: "Tests", qa: "QA", security: "Security", design: "Design" };
const PASS: Record<string, string> = { tests: "tests:green", qa: "qa:passed", security: "security:passed", design: "design:passed" };
const FAIL: Record<string, string> = { tests: "tests:failing", qa: "qa:failed", security: "security:findings", design: "design:changes" };

/** The verdicts that failed (any failure label, needed or not: it holds the PR, as the backend's `verdicts_hold`), and
 *  the needed ones (from its LoftFlow) not passed on its current head. Labels match ignoring case. A PR Loft doesn't
 *  track has no `needs`, so only a failure label holds it. */
export function pendingVerdicts(pr: PullRequest): { failed: string[]; waiting: string[] } {
  const needs = pr.needs ?? [];
  const have = new Set((pr.labels ?? []).map((l) => l.toLowerCase()));
  const onHead = !!pr.head_sha && pr.passes_sha === pr.head_sha;
  const failed = Object.keys(FAIL).filter((k) => have.has(FAIL[k]));
  const waiting = needs.filter((k) => !failed.includes(k) && !(onHead && have.has(PASS[k])));
  return { failed, waiting };
}

/** Open: GitHub's "open", or a PR Loft hasn't read yet (""). */
export function isOpen(pr: PullRequest) {
  return pr.state === "open" || pr.state === "";
}

/** Whether Merge is the highlighted action: only when nothing holds the PR, branch protection included. */
export function mergeIsPrimary(icon: MergeIcon) {
  return icon !== "changes" && icon !== "waiting" && icon !== "blocked";
}

/** What the merge box says: the verdicts its LoftFlow still waits for, then GitHub's own terms; `after` is the open PR this one is stacked on. */
export function mergeability(pr: PullRequest, after?: number | null): { tone: Tone; icon: MergeIcon; label: string; detail?: string; canMerge: boolean } {
  if (pr.state === "merged")
    return {
      tone: "merged",
      icon: "merged",
      label: "Merged",
      detail: [pr.merged_by && `by ${pr.merged_by}`, pr.merged_at && relTime(pr.merged_at)].filter(Boolean).join(" · "),
      canMerge: false,
    };
  if (pr.state === "closed") return { tone: "bad", icon: "closed", label: "Closed without merging", canMerge: false };
  if (pr.draft) return { tone: "muted", icon: "draft", label: "Draft", detail: "Mark it ready for review on GitHub before merging.", canMerge: false };
  if (pr.mergeable === false || pr.mergeable_state === "dirty")
    return { tone: "bad", icon: "conflict", label: "Has merge conflicts", detail: `Conflicts with ${pr.base_ref || "the base branch"} must be resolved first.`, canMerge: false };
  if (pr.mergeable === null || pr.mergeable_state === "unknown" || pr.mergeable_state === "")
    return { tone: "muted", icon: "checking", label: "Checking mergeability…", canMerge: false };
  if (after) return { tone: "muted", icon: "stacked", label: `After #${after}`, detail: `Stacked on #${after}: merge that one first.`, canMerge: false };
  const { failed, waiting } = pendingVerdicts(pr);
  const roles = (kinds: string[]) => kinds.map((k) => ROLE[k] ?? k).join(", ");
  // GitHub's own warning, kept beside a verdict that holds the PR.
  const gh = { blocked: "Blocked by branch protection", behind: "Branch is behind base", unstable: "Some checks failed" }[pr.mergeable_state ?? ""];
  const withGh = (label: string) => (gh ? `${label} · ${gh}` : label);
  if (failed.length) return { tone: "bad", icon: "changes", label: withGh(`${roles(failed)} asked for changes`), detail: "A fix pushed to the branch goes back to review.", canMerge: true };
  if (waiting.length) {
    const passed = (pr.needs ?? []).length - waiting.length;
    return { tone: "muted", icon: "waiting", label: withGh(`Waits for ${roles(waiting)}`), detail: `${gh ? "" : "No conflicts. "}${passed} of ${(pr.needs ?? []).length} verdicts passed on this head.`, canMerge: true };
  }
  switch (pr.mergeable_state) {
    case "blocked":
      return { tone: "warn", icon: "blocked", label: "Blocked by branch protection", detail: "Required reviews or checks haven't passed yet.", canMerge: true };
    case "behind":
      return { tone: "warn", icon: "warn", label: "Branch is behind base", detail: `No conflicts, but ${pr.head_ref} is behind ${pr.base_ref}.`, canMerge: true };
    case "unstable":
      return { tone: "warn", icon: "warn", label: "No conflicts, but some checks failed", canMerge: true };
    default:
      return { tone: "good", icon: "ready", label: "Ready to merge", detail: "No conflicts with the base branch.", canMerge: true };
  }
}
