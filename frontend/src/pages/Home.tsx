import { useEffect, useMemo, useRef, useState } from "react";
import { Link, useNavigate } from "react-router";
import { CircleDot, ExternalLink, GitPullRequest, KeyRound, Plus, RefreshCw } from "lucide-react";
import type { GithubItem } from "../lib/api";
import { fmtNum } from "../lib/format";
import { Callout, ErrorLine } from "../components/Callout";
import { ActionButton } from "../components/ActionButton";
import { relTime } from "../lib/time";
import { useRepos } from "../hooks/lists";
import { useInfo } from "../hooks/useOffered";
import { useGithubInfo, useRefresh } from "../hooks/useGithubInfo";
import { Heatmap, WeeklyBars } from "../components/Charts";
import { sum } from "../components/ProjectCard";
import { AgentActivity } from "./AgentActivity";
import { pickGreeting } from "../lib/greetings";
import { projectHref } from "../lib/projectPage";
import { NewProjectDialog } from "./NewProjectDialog";

function weekly(daily: number[]) {
  const out: number[] = [];
  for (let end = daily.length; end > 0; end -= 7) out.push(sum(daily.slice(Math.max(0, end - 7), end)));
  return out;
}

/** The page Loft opens on, until the new Home: the greeting, the 30-day numbers, the agents, activity and open
 *  pull requests and issues across every project. The projects themselves are on Projects. */
export default function HomePage() {
  const repos = useRepos().items;
  const github = useGithubInfo();
  const { gh, loading: ghLoading } = github;
  const info = useInfo();
  const { refreshing, refresh } = useRefresh(github);
  const navigate = useNavigate();
  const openProject = (name: string) => navigate(projectHref(name));
  const [loadedAt, setLoadedAt] = useState<Date | null>(null);
  const [greeting] = useState(pickGreeting);
  const [creating, setCreating] = useState(false);
  // Focus goes back to the button that opened the dialog.
  const opener = useRef<HTMLButtonElement | null>(null);
  const openNew = (e: React.MouseEvent<HTMLButtonElement>) => {
    opener.current = e.currentTarget;
    setCreating(true);
  };
  const closeNew = () => {
    setCreating(false);
    requestAnimationFrame(() => opener.current?.focus());
  };

  // The list loads (again) on its own: a load or a Refresh marks the time.
  useEffect(() => {
    if (repos) setLoadedAt(new Date());
  }, [repos]);
  const totals = useMemo(() => {
    const rs = repos ?? [];
    const daily = Array(182).fill(0) as number[];
    rs.forEach((r) => r.daily.forEach((v, i) => (daily[i] += v)));
    const ghs = Object.values(gh);
    return {
      daily,
      commits30: sum(daily.slice(-30)),
      commitsPrev30: sum(daily.slice(-60, -30)),
      prs: ghs.reduce((a, g) => a + g.pulls.length, 0),
      issues: ghs.reduce((a, g) => a + g.issues.length, 0),
      dirty: rs.filter((r) => r.staged + r.modified + r.untracked > 0).length,
      ghErrors: ghs.filter((g) => g.error).length,
    };
  }, [repos, gh]);

  const allPulls = useMemo(
    () => Object.entries(gh).flatMap(([repo, g]) => g.pulls.map((p) => ({ repo, ...p }))).sort((a, b) => b.updated_at.localeCompare(a.updated_at)),
    [gh],
  );
  const allIssues = useMemo(
    () => Object.entries(gh).flatMap(([repo, g]) => g.issues.map((p) => ({ repo, ...p }))).sort((a, b) => b.updated_at.localeCompare(a.updated_at)),
    [gh],
  );

  const mostActive = useMemo(
    () =>
      (repos ?? [])
        .map((r) => ({ name: r.name, n: sum(r.daily.slice(-30)) }))
        .filter((r) => r.n > 0)
        .sort((a, b) => b.n - a.n)
        .slice(0, 5),
    [repos],
  );

  const delta = totals.commits30 - totals.commitsPrev30;

  return (
    <div className="h-full overflow-y-auto">
      {/* hero */}
      <section className="relative overflow-hidden border-b border-line">
        <div className="hairline-grid absolute inset-0 [mask-image:linear-gradient(to_bottom,black,transparent)]" />
        <div className="pointer-events-none absolute -top-40 right-[-10%] h-[420px] w-[620px] rounded-full bg-[radial-gradient(closest-side,rgb(200_242_109/0.13),transparent)] blur-2xl" />
        <div className="pointer-events-none absolute -top-20 right-[25%] h-[300px] w-[400px] rounded-full bg-[radial-gradient(closest-side,rgb(140_184_255/0.07),transparent)] blur-2xl" />
        <div className="relative mx-auto max-w-[1600px] px-5 pb-10 pt-12">
          <div className="flex flex-wrap items-end justify-between gap-6">
            <div className="animate-rise">
              <div className="eyebrow mb-4">{info?.projects_dir ?? "~/projects"} · {repos?.length ?? "—"} repositories</div>
              <h1 className="max-w-3xl text-balance font-serif text-[52px] leading-[1.02] tracking-tight text-fg">
                {/* each half stays whole, so lines only break between them */}
                <span className="inline-block">{greeting[0]}</span> <em className="inline-block text-accent">{greeting[1]}</em>
              </h1>
            </div>
            <div className="flex items-center gap-3">
              {loadedAt && <span className="font-mono text-[11px] text-fg-3">updated {relTime(loadedAt.toISOString())}</span>}
              <ActionButton variant="secondary" icon={<RefreshCw className="size-3.5" />} pending={refreshing.busy} pendingLabel="Refreshing…" onClick={refresh}>
                Refresh
              </ActionButton>
              <button className="btn-primary" onClick={openNew} aria-label="New project">
                <Plus className="size-3.5" /> <span className="max-sm:hidden">New project</span>
              </button>
            </div>
            <ErrorLine error={refreshing.error} className="w-full text-right" />
          </div>

          <div className="mt-10 grid grid-cols-2 gap-px overflow-hidden rounded-2xl border border-line bg-line md:grid-cols-5">
            <Stat label="Repositories" value={repos ? String(repos.length) : null} />
            <Stat
              label="Commits · 30d"
              value={repos ? fmtNum(totals.commits30) : null}
              sub={repos ? `${delta >= 0 ? "+" : ""}${delta} vs prior 30d` : undefined}
            />
            <Stat label="Open pull requests" value={ghLoading && !allPulls.length ? null : String(totals.prs)} />
            <Stat label="Open issues" value={ghLoading && !allIssues.length ? null : String(totals.issues)} />
            <Stat label="Uncommitted work" value={repos ? String(totals.dirty) : null} sub="repos with local changes" />
          </div>
        </div>
      </section>

      <div className="mx-auto max-w-[1600px] space-y-6 px-5 py-8">
        {info && !info.github_token && totals.ghErrors > 0 && (
          <Callout tone="warn" icon={<KeyRound />}>
            <span className="text-fg">GitHub data is limited.</span> {totals.ghErrors} repo{totals.ghErrors > 1 ? "s" : ""} couldn't be read,
            probably because they're private. Add a GitHub token in <Link to="/settings" className="text-accent underline decoration-accent/30 underline-offset-2">Settings</Link> to see
            their pull requests and issues.
          </Callout>
        )}

        <AgentActivity />

        {/* activity */}
        <section className="grid gap-6 lg:grid-cols-[1fr_320px]">
          <div className="panel p-5">
            <div className="mb-4 flex items-baseline justify-between">
              <div>
                <div className="eyebrow">Activity</div>
                <div className="mt-1 text-[15px]">Commits across all repositories · last 26 weeks</div>
              </div>
              <div className="font-mono text-[12px] text-fg-3">{fmtNum(sum(totals.daily))} total</div>
            </div>
            {repos ? (
              <div className="flex flex-wrap items-start gap-8">
                <div className="overflow-x-auto pb-1">
                  <Heatmap daily={totals.daily} cell={12} gap={3} />
                </div>
                <div className="min-w-[240px] flex-1">
                  <div className="mb-2 flex items-baseline justify-between font-mono text-[10.5px] text-fg-3">
                    <span>Weekly commits</span>
                    <span>peak {Math.max(0, ...weekly(totals.daily))}/wk</span>
                  </div>
                  <WeeklyBars daily={totals.daily} height={118} />
                </div>
              </div>
            ) : (
              <div className="skeleton h-[124px] rounded-lg" />
            )}
          </div>
          <div className="panel p-5">
            <div className="eyebrow mb-3">Most active · 30d</div>
            {mostActive.length === 0 && <div className="text-[13px] text-fg-3">No commits in the last 30 days.</div>}
            <ol className="space-y-2.5">
              {mostActive.map((r, i) => (
                <li key={r.name}>
                  <button className="group flex w-full items-center gap-3 text-left" onClick={() => openProject(r.name)}>
                    <span className="w-4 font-mono text-[11px] text-fg-3">{i + 1}</span>
                    <span className="flex-1 truncate text-[13.5px] group-hover:text-accent">{r.name}</span>
                    <span className="h-1 w-16 overflow-hidden rounded-full bg-ink-700">
                      <span className="block h-full rounded-full bg-accent" style={{ width: `${(r.n / mostActive[0].n) * 100}%` }} />
                    </span>
                    <span className="w-8 text-right font-mono text-[11px] text-fg-2">{r.n}</span>
                  </button>
                </li>
              ))}
            </ol>
          </div>
        </section>

        {/* PRs + issues */}
        <section className="grid gap-6 lg:grid-cols-2">
          <ItemList
            title="Open pull requests"
            icon={<GitPullRequest className="size-3.5" />}
            items={allPulls}
            loading={ghLoading && !allPulls.length}
            empty="No open pull requests."
            onRepo={openProject}
          />
          <ItemList
            title="Open issues"
            icon={<CircleDot className="size-3.5" />}
            items={allIssues}
            loading={ghLoading && !allIssues.length}
            empty="No open issues."
            onRepo={openProject}
            seeAll="/issues?source=github"
          />
        </section>
      </div>

      {creating && <NewProjectDialog projectsDir={info?.projects_dir} onClose={closeNew} />}
    </div>
  );
}

function Stat({ label, value, sub }: { label: string; value: string | null; sub?: string }) {
  return (
    <div className="bg-ink-900 px-5 py-4">
      <div className="eyebrow">{label}</div>
      {value === null ? (
        <div className="skeleton mt-2 h-9 w-16 rounded-md" />
      ) : (
        <div className="mt-1.5 font-serif text-[40px] leading-none tracking-tight tabular-nums">{value}</div>
      )}
      {sub && <div className="mt-1.5 font-mono text-[11px] text-fg-3">{sub}</div>}
    </div>
  );
}

function ItemList({
  title, icon, items, loading, empty, onRepo, seeAll,
}: {
  title: string;
  icon: React.ReactNode;
  items: (GithubItem & { repo: string })[];
  loading: boolean;
  empty: string;
  onRepo: (r: string) => void;
  seeAll?: string;
}) {
  return (
    <div className="panel flex min-w-0 max-h-[380px] flex-col">
      <div className="flex items-center justify-between border-b border-line px-5 py-3.5">
        <div className="flex items-center gap-2 text-[13.5px] text-fg">
          <span className="text-fg-3">{icon}</span> {title}
        </div>
        <div className="flex items-center gap-3">
          <span className="font-mono text-[11px] text-fg-3">{items.length}</span>
          {seeAll && (
            <Link to={seeAll} className="text-[12px] text-fg-3 hover:text-accent">
              See all →
            </Link>
          )}
        </div>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto">
        {loading && (
          <div className="space-y-2 p-4">
            {[0, 1, 2].map((i) => <div key={i} className="skeleton h-10 rounded-lg" />)}
          </div>
        )}
        {!loading && items.length === 0 && <div className="px-5 py-8 text-center text-[13px] text-fg-3">{empty}</div>}
        {items.map((it) => (
          <a
            key={`${it.repo}#${it.number}`}
            href={it.url}
            target="_blank"
            rel="noreferrer"
            className="group flex items-start gap-3 border-b border-line px-5 py-3 last:border-0 hover:bg-white/[0.02]"
          >
            <span className="mt-0.5 font-mono text-[11px] text-fg-3">#{it.number}</span>
            <div className="min-w-0 flex-1">
              <div className="truncate text-[13.5px] group-hover:text-accent">
                {it.draft && <span className="mr-1.5 chip py-0 text-[10px]">draft</span>}
                {it.title}
              </div>
              <div className="mt-0.5 flex flex-wrap items-center gap-x-2 font-mono text-[11px] text-fg-3">
                <button
                  className="hover:text-fg"
                  onClick={(e) => {
                    e.preventDefault();
                    onRepo(it.repo);
                  }}
                >
                  {it.repo}
                </button>
                <span>·</span>
                <span>{it.author}</span>
                <span>·</span>
                <span>{relTime(it.updated_at)}</span>
                {it.labels.slice(0, 3).map((l) => <span key={l} className="chip py-0 text-[10px]">{l}</span>)}
              </div>
            </div>
            <ExternalLink className="mt-1 size-3 shrink-0 text-fg-3 opacity-0 group-hover:opacity-100" />
          </a>
        ))}
      </div>
    </div>
  );
}

