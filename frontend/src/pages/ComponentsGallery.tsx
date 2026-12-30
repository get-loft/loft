// Settings → Components: every Component in the registry, with a live example drawn by the chat's own code, and the
// Components only Loft places. A gallery to read: nothing to save.
import { useCallback, useEffect, useState } from "react";
import { Blocks, CircleHelp, ClipboardList, Flag, ListChecks, ShieldCheck, TriangleAlert, type LucideIcon } from "lucide-react";
import { api, type PullRequest, type RegistryComponent, type Task } from "../lib/api";
import { SettingsCard } from "../components/SettingsCard";
import { Callout } from "../components/Callout";
import { ImageComponent, MessageComponents, draws } from "./agents/Components";
import { PrsContext } from "./agents/TaggedPrs";
import { IssueCard, githubIssue } from "./agents/IssueCard";

/** Icons for Loft's own Components; one Loft adds later gets the Components icon until it has its own. */
const LOFTS_ICONS: Record<string, LucideIcon> = { permission: ShieldCheck, question: CircleHelp, plan: ClipboardList, grill_round: ListChecks, end_of_planning: Flag };

/** The image's registry example is a file in an agent's workspace, so the gallery draws a picture it ships instead:
 * a checkout page with its Pay button, as the example's caption says. */
const CHECKOUT_SVG = `<svg xmlns="http://www.w3.org/2000/svg" width="480" height="300" viewBox="0 0 480 300">
<rect width="480" height="300" rx="14" fill="#1b1b20"/>
<rect width="480" height="34" rx="14" fill="#26262c"/><rect y="20" width="480" height="14" fill="#26262c"/>
<circle cx="20" cy="17" r="5" fill="#f2726d"/><circle cx="38" cy="17" r="5" fill="#f2c46d"/><circle cx="56" cy="17" r="5" fill="#5fd4b8"/>
<rect x="84" y="10" width="220" height="14" rx="7" fill="#33333a"/>
<rect x="32" y="56" width="120" height="14" rx="4" fill="#e8e7e3"/>
<g fill="#33333a"><rect x="32" y="90" width="56" height="56" rx="8"/><rect x="32" y="160" width="56" height="56" rx="8"/></g>
<g fill="#a9a8a3"><rect x="104" y="98" width="150" height="10" rx="4"/><rect x="104" y="168" width="120" height="10" rx="4"/></g>
<g fill="#5c5c60"><rect x="104" y="118" width="90" height="8" rx="4"/><rect x="104" y="188" width="70" height="8" rx="4"/></g>
<g fill="#e8e7e3"><rect x="226" y="118" width="40" height="10" rx="4"/><rect x="226" y="188" width="40" height="10" rx="4"/></g>
<rect x="296" y="56" width="152" height="214" rx="10" fill="#232328"/>
<g fill="#a9a8a3"><rect x="312" y="74" width="60" height="8" rx="4"/><rect x="312" y="96" width="80" height="8" rx="4"/><rect x="312" y="118" width="50" height="8" rx="4"/></g>
<g fill="#e8e7e3"><rect x="400" y="74" width="32" height="8" rx="4"/><rect x="400" y="96" width="32" height="8" rx="4"/><rect x="400" y="118" width="32" height="8" rx="4"/></g>
<rect x="312" y="142" width="120" height="1" fill="#3a3a40"/>
<rect x="312" y="156" width="44" height="12" rx="4" fill="#e8e7e3"/><rect x="384" y="156" width="48" height="12" rx="4" fill="#e8e7e3"/>
<rect x="312" y="222" width="120" height="32" rx="8" fill="#c8f26d"/><rect x="356" y="234" width="32" height="8" rx="4" fill="#08090a"/>
</svg>`;
const CHECKOUT_URL = "data:image/svg+xml;charset=utf-8," + encodeURIComponent(CHECKOUT_SVG);

/** The pull requests and issue the examples name aren't tracked on any Loft, so the gallery draws them from made-up
 * ones: a PR ready to merge, one stacked on it with checks running, then a draft. Never stale, so nothing refreshes. */
const PR_LOOKS: Pick<PullRequest, "title" | "draft" | "mergeable_state" | "checks" | "head_ref" | "base_ref">[] = [
  { title: "Refund webhooks retry on a 5xx", draft: false, mergeable_state: "clean", checks: { total: 6, passed: 6, failed: 0, pending: 0 }, head_ref: "refund-retry", base_ref: "main" },
  { title: "Gift card balance on the order page", draft: false, mergeable_state: "clean", checks: { total: 6, passed: 4, failed: 0, pending: 2 }, head_ref: "gift-card", base_ref: "refund-retry" },
  { title: "Checkout copy for the Pay button", draft: true, mergeable_state: "clean", checks: { total: 6, passed: 6, failed: 0, pending: 0 }, head_ref: "pay-copy", base_ref: "main" },
];
function examplePrs(example: unknown): PullRequest[] {
  const urls = (example as { pull_requests?: string[] } | null)?.pull_requests ?? [];
  return urls.flatMap((url, i) => {
    const m = /github\.com\/([\w.-]+\/[\w.-]+)\/pull\/(\d+)/.exec(url);
    if (!m) return [];
    return [{
      ...PR_LOOKS[i % PR_LOOKS.length], id: `example-${i}`, agent_id: "", slug: m[1].toLowerCase(), number: Number(m[2]), url, tool_use_id: null,
      state: "open", mergeable: true, merge_methods: ["squash"], author: "", additions: 0, deletions: 0,
      changed_files: 0, commits: 1, comments: 0, merged_by: null, merged_at: null, closed_at: null, error: null, checked_at: "9999-01-01T00:00:00Z",
      created_at: "2026-01-01T00:00:00Z",
    }];
  });
}
function exampleIssue(example: unknown): Task | null {
  const gh = githubIssue(String((example as { url?: string } | null)?.url ?? ""));
  if (!gh) return null;
  const at = "2026-01-01T00:00:00Z";
  return {
    id: "example", title: "Refund webhooks retry on a 5xx", description: "", labels: [], owner: "", state: "open", kind: "work", status: "in_progress",
    priority: "normal", project: gh.repo.split("/")[1], agent_id: null, parent_id: null, depends_on: [], due_at: null, created_by: "user", note: "",
    summary: "", error: "", created_at: at, updated_at: at, started_at: at, completed_at: null,
    github: { repo: gh.repo, number: gh.number, url: `https://github.com/${gh.repo}/issues/${gh.number}`, state: "open", updated_at: at },
  };
}

export function ComponentsGallery() {
  const [list, setList] = useState<RegistryComponent[] | null>(null);
  const [failed, setFailed] = useState(false);
  const load = useCallback(() => {
    setFailed(false);
    api.components().then(setList, () => setFailed(true));
  }, []);
  useEffect(load, [load]);

  if (failed)
    return (
      <Callout tone="bad" icon={<TriangleAlert />} action={<button type="button" className="btn shrink-0" onClick={load}>Try again</button>}>
        Couldn't load the Components.
      </Callout>
    );
  if (!list)
    return (
      <div aria-busy className="space-y-5">
        {[0, 1].map((i) => (
          <div key={i} className="panel space-y-3 p-5">
            <div className="skeleton h-[18px] w-36 rounded-lg" />
            <div className="skeleton h-2.5 w-3/5 rounded-lg" />
            <div className="skeleton h-[150px] rounded-xl" />
          </div>
        ))}
      </div>
    );
  const lofts = list.filter((c) => !c.agents);
  return (
    <>
      {list.filter((c) => c.agents).map((c) => (
        <SettingsCard
          key={c.name}
          id={`component-${c.name}`}
          title={
            <span className="flex flex-wrap items-center gap-2">
              {c.title}
              <span className="chip font-normal tracking-normal">{c.name}</span>
            </span>
          }
          description={c.purpose}
        >
          {c.name === "image" ? (
            <div className="rounded-xl border border-line bg-ink-950 p-3.5">
              <ImageComponent data={{ url: CHECKOUT_URL, caption: String((c.example as { caption?: string } | null)?.caption ?? "") }} />
            </div>
          ) : c.name === "pull_requests" ? (
            // An example: nothing in it can be merged or opened.
            <div inert className="rounded-xl border border-line bg-ink-950 p-3.5">
              <PrsContext.Provider value={examplePrs(c.example)}>
                <MessageComponents list={[{ name: c.name, data: c.example, text: "" }]} />
              </PrsContext.Provider>
            </div>
          ) : c.name === "issue" ? (
            exampleIssue(c.example) && (
              <div inert className="rounded-xl border border-line bg-ink-950 p-3.5">
                <IssueCard task={exampleIssue(c.example)!} all={[]} />
              </div>
            )
          ) : draws({ name: c.name, data: c.example, text: "" }) && (
            <div className="rounded-xl border border-line bg-ink-950 p-3.5">
              <MessageComponents list={[{ name: c.name, data: c.example, text: "" }]} />
            </div>
          )}
          {c.fields.length > 0 && (
            <div>
              <span className="eyebrow block pb-1.5">Data</span>
              <dl className="divide-y divide-line border-t border-line">
                {c.fields.map((f) => (
                  <div key={f.name} className="grid grid-cols-[minmax(0,1fr)_auto] gap-x-3 gap-y-1 py-2 lg:grid-cols-[150px_130px_minmax(0,1fr)]">
                    <dt className="min-w-0 font-mono text-[12px] text-fg [overflow-wrap:anywhere]">{f.name}</dt>
                    <dd className="font-mono text-[11px] text-fg-3 max-lg:text-right">{f.type}{f.optional && ", optional"}</dd>
                    {f.description && <dd className="col-span-2 text-[12.5px] leading-[1.45] text-fg-2 lg:col-span-1">{f.description}</dd>}
                  </div>
                ))}
              </dl>
            </div>
          )}
        </SettingsCard>
      ))}
      {lofts.length > 0 && (
        <SettingsCard id="placed-by-loft" title="Placed by Loft" description="Loft's own tools place these. Agents can't show them.">
          <ul className="divide-y divide-line">
            {lofts.map((c) => {
              const Icon = LOFTS_ICONS[c.name] ?? Blocks;
              return (
                <li key={c.name} className="flex items-center gap-3 py-2.5 first:pt-0 last:pb-0">
                  <Icon className="size-4 shrink-0 text-fg-3" aria-hidden />
                  <div className="min-w-0 flex-1">
                    <p className="text-[13.5px] text-fg">{c.title}</p>
                    <p className="text-[11.5px] text-fg-3">{c.purpose}</p>
                  </div>
                  <span className="chip shrink-0">placed by Loft</span>
                </li>
              );
            })}
          </ul>
        </SettingsCard>
      )}
    </>
  );
}
