import type { PullRequest } from "./api";
import { isOpen } from "./mergeability.ts";

/** A pull request a message names: by `#N`, `owner/repo#N` or its GitHub link. */
type Ref = { slug: string | null; number: number };

// `owner/repo#N` or `#N` starting a word, or a GitHub pull request link. Like the backend's tags (tags.rs).
const REF = /(?<![\w/#])(?:([\w.-]+\/[\w.-]+))?#(\d{1,9})(?![\w/]|\.\w)|https?:\/\/github\.com\/([\w.-]+\/[\w.-]+)\/pull\/(\d{1,9})/g;

// What may stand between two refs of one list: "a/b#1, #2", "a/b#1 and #2", "a/b#1, #2 & #3".
const LIST_GAP = /^(?:\s|,|&|\band\b|\bor\b)+$/i;

// A numbered list item marker, at a line start or after a space, so one-line lists count too: "1. ", "… 2) ".
// One or two digits, so a sentence ending in a count ("cargo ran 1734. #5 is red") isn't an item.
const NUMBERED_ITEM = /(?:^|\s)(\d{1,2})[.)](?=\s)/gm;

/**
 * Where the items of `prose`'s numbered list are, as [start, end) spans in order: the first run of markers counting
 * up from 1 (1, 2, 3…), two items at least, on separate lines or on one. The last item ends with its line.
 * None when there's no such run: a sentence ending in a number ("Fixed in round 2. #5") isn't a list.
 */
function listItems(prose: string): [number, number][] {
  const marks = [...prose.matchAll(NUMBERED_ITEM)].map((m) => ({ n: Number(m[1]), at: m.index + m[0].indexOf(m[1]) }));
  for (let i = 0; i < marks.length; i++) {
    let j = i;
    while (marks[i].n === 1 && j + 1 < marks.length && marks[j + 1].n === marks[j].n + 1) j++;
    if (j === i) continue;
    const run = marks.slice(i, j + 1);
    return run.map((m, k) => {
      const eol = prose.indexOf("\n", m.at);
      return [m.at, run[k + 1]?.at ?? (eol < 0 ? prose.length : eol)];
    });
  }
  return [];
}

/**
 * The pull requests `text` names, without repeats: those named in a numbered list (`1.` `2.` … counting up from 1, on its own lines or inline) first, in list order,
 * then the rest in the order it names them. Code isn't searched. A bare `#N` that continues a list started by
 * `owner/repo#M` is in that repo.
 */
export function parseRefs(text: string): Ref[] {
  const prose = text.replace(/```[\s\S]*?```|`[^`\n]*`/g, " ");
  const items = listItems(prose);
  const listed: Ref[] = [];
  const rest: Ref[] = [];
  let prevEnd = 0;
  let prevSlug: string | null = null;
  for (const m of prose.matchAll(REF)) {
    const own = (m[1] ?? m[3])?.toLowerCase() ?? null;
    const slug: string | null = own ?? (prevSlug && LIST_GAP.test(prose.slice(prevEnd, m.index)) ? prevSlug : null);
    prevEnd = m.index + m[0].length;
    prevSlug = slug;
    (items.some(([start, end]) => m.index >= start && m.index < end) ? listed : rest).push({ slug, number: Number(m[2] ?? m[4]) });
  }
  const out: Ref[] = [];
  for (const r of [...listed, ...rest]) if (!out.some((o) => o.slug === r.slug && o.number === r.number)) out.push(r);
  return out;
}

/**
 * The tracked pull requests `text` names, in `parseRefs` order. A bare `#N` (outside an `owner/repo#M` list) means the agent's `project`
 * (or the only tracked PR with that number when it has none). A PR tracked for several agents counts once,
 * as its most recently checked copy.
 */
export function namedPrs(text: string, project: string, prs: PullRequest[]): PullRequest[] {
  const repo = (p: PullRequest) => p.slug.split("/").pop() ?? "";
  const out: PullRequest[] = [];
  for (const r of parseRefs(text)) {
    let hits = prs.filter((p) => p.number === r.number && (r.slug ? p.slug.toLowerCase() === r.slug : !project || repo(p) === project));
    if (!r.slug && !project && new Set(hits.map((p) => p.slug)).size > 1) hits = [];
    const pr = hits.sort((a, b) => (b.checked_at ?? "").localeCompare(a.checked_at ?? ""))[0];
    if (pr && !out.some((p) => p.slug === pr.slug && p.number === pr.number)) out.push(pr);
  }
  return out;
}

/** A row of the merge-order card: the PR and, when it's stacked on another open PR of the list, that PR's number. */
export type MergeRow = { pr: PullRequest; after: number | null };

/**
 * The merge order of `prs` (as `namedPrs` returns them): open ones as named (a numbered merge list first), a PR stacked on another right after it,
 * then merged and closed ones. A PR whose base branch is another listed open PR's head is stacked on it and waits for it.
 */
export function mergeOrder(prs: PullRequest[]): MergeRow[] {
  const open = prs.filter(isOpen);
  const baseOf = (pr: PullRequest) => open.find((o) => o !== pr && o.slug === pr.slug && !!o.head_ref && o.head_ref === pr.base_ref);
  const out: MergeRow[] = [];
  const add = (pr: PullRequest) => {
    if (out.some((r) => r.pr === pr)) return;
    out.push({ pr, after: baseOf(pr)?.number ?? null });
    for (const o of open) if (baseOf(o) === pr) add(o);
  };
  for (const pr of open) if (!baseOf(pr)) add(pr);
  for (const pr of open) add(pr); // PRs stacked on each other in a loop have no base to start from
  return [...out, ...prs.filter((pr) => !isOpen(pr)).map((pr) => ({ pr, after: null }))];
}

/** How a row names its PR: `#N` in the agent's project (or, without one, the first named PR's repo), else `owner/repo#N`. */
export function refLabel(pr: PullRequest, prs: PullRequest[], project: string): string {
  const repo = (p: PullRequest) => p.slug.split("/").pop() ?? "";
  const home = project || (prs[0] ? repo(prs[0]) : "");
  return repo(pr) === home ? `#${pr.number}` : `${pr.slug}#${pr.number}`;
}
