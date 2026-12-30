import { useCallback, useEffect, useRef, useState } from "react";
import { Link } from "react-router";
import { CircleDot, Play } from "lucide-react";
import { api, type IssueDelivery, type Task } from "../../lib/api";
import { useTasks } from "../../hooks/lists";
import { issueIdFrom, issueIds } from "../../lib/issueLinks";
import { isDeliverableSpec, isStandaloneTicket } from "../../lib/standaloneTicket";
import { isSpec, specProgress } from "../../lib/issueOrder";
import { githubProgress, ownerFact, specOwner } from "../../lib/specViews";
import { startDeliveryLabel, startGroups, startStep } from "../../lib/startDelivery";
import { taskStatus, toneText } from "../../lib/taskStatus";
import { issueCardAction } from "../../lib/deliveryState";
import { latestOnly } from "../../lib/latest";
import { useAction } from "../../lib/useAction";
import { useIssueClick } from "../../lib/openIssue";
import { cx } from "../../lib/format";
import { ActionButton } from "../../components/ActionButton";
import { ErrorLine } from "../../components/Callout";
import { DesignWait } from "../../components/DesignWait";
import { StartWarning } from "../../components/StartWarning";
import { GroupChoice } from "../../components/GroupChoice";
import { TaskStatus } from "../../components/TaskStatus";
import { DeliveryStateLine } from "../../components/DeliveryStateLine";
import { announceIssueDelivery, DeliveryButtons, useIssueDeliveryEvents } from "../TaskActions";
import { ComponentFrame } from "./ComponentFrame";

/** The cards for the Loft issues `text` links to (`/issues/<id>`); a link to an issue Loft doesn't list gets none.
 *  `skip`: the links of the issues the message already places with `show`. */
export function MessageIssues({ text, skip = [], className }: { text: string; skip?: string[]; className?: string }) {
  const ids = issueIds(text);
  // Only a message that links an issue reads the issue list.
  return ids.length ? <LinkedIssues ids={ids} skip={skip} className={className} /> : null;
}

function LinkedIssues({ ids, skip, className }: { ids: string[]; skip: string[]; className?: string }) {
  const all = useTasks().items;
  const shown = skip.map((u) => issueFor(u, all ?? []));
  const found = ids.map((id) => all?.find((t) => t.id === id)).filter((t): t is Task => !!t && !shown.includes(t));
  return found.length ? <div className={cx("grid gap-2", className)}>{found.map((t) => <IssueCard key={t.id} task={t} all={all ?? []} />)}</div> : null;
}

/** The GitHub issue a link points to: `owner/repo` (lowercase) and its number. */
export function githubIssue(url: string): { repo: string; number: number } | null {
  const m = /^https:\/\/github\.com\/([\w.-]+\/[\w.-]+)\/issues\/(\d{1,9})\/?$/.exec(url.trim());
  return m ? { repo: m[1].toLowerCase(), number: Number(m[2]) } : null;
}

/** The Loft issue a link names: its Loft link (`/issues/<id>`), or the GitHub link of the issue it mirrors. */
export function issueFor(url: string, all: Task[]): Task | undefined {
  const id = issueIdFrom(url.trim());
  if (id) return all.find((t) => t.id === id);
  const gh = githubIssue(url);
  return gh ? all.find((t) => t.github?.repo.toLowerCase() === gh.repo && t.github.number === gh.number) : undefined;
}

/** A Loft issue as a card, like pull request cards: status, spec or ticket, title, project, a spec's ticket count or a
 *  ticket's parent, and on a spec the button its page and the grill's end card would show ([`issueCardAction`]):
 *  Start delivery on one waiting for it (it asks which group delivers it when agents of more than one group work in
 *  the project, then warns of tickets that wait), Resume when it stopped, Reopen delivery when it's done with tickets
 *  published since, beside its live state line. A spec someone else owns says who delivers it and counts its tickets
 *  on GitHub, with no Start; one with no Owner says it's open to the team. The card opens the issue. */
export function IssueCard({ task: t, all }: { task: Task; all: Task[] }) {
  const spec = isSpec(t);
  const deliverable = isDeliverableSpec(t);
  // A standalone ticket's card reads its Delivery only for the wait for the design, with Skip design (#680).
  const alone = !spec && isStandaloneTicket(t);
  const [d, setD] = useState<IssueDelivery | null | undefined>(undefined);
  // What Start asks before it starts: which group delivers it, then whether to start with tickets that wait.
  const [ask, setAsk] = useState<"group" | "warn" | null>(null);
  const [group, setGroup] = useState<string | null>(null);
  // Cancel on the group choice hands focus back to Start delivery.
  const startRef = useRef<HTMLButtonElement>(null);
  const [refocus, setRefocus] = useState(0);
  useEffect(() => {
    if (refocus) startRef.current?.focus();
  }, [refocus]);
  const start = useAction();
  const resume = useAction();
  const reopen = useAction();
  const actions = [start, resume, reopen];
  const onClick = useIssueClick(t.id);
  // Read again whenever the Delivery changes, so the button and the state line stay live; only the newest answer shows.
  const [latest] = useState(() => latestOnly<IssueDelivery | null>(setD));
  // A failed reload keeps what the card shows; a failed first read shows no Delivery.
  const reload = useCallback(() => latest.load(api.issueDelivery(t.id)), [t.id, latest]);
  useEffect(() => {
    latest.start();
    if (deliverable || alone) latest.load(api.issueDelivery(t.id).catch(() => null));
    return () => latest.stop();
  }, [t.id, deliverable, alone, latest]);
  useIssueDeliveryEvents(t, reload, deliverable || alone);
  // As the issue page and the Specs list count them: the Delivery's tickets, else GitHub's sub-issues, else its Loft
  // children. Worded as on iOS: "2 of 5 tickets done".
  const tickets = d?.tickets?.length ? d.tickets : undefined;
  const owner = specOwner(d);
  const other = owner?.kind === "other" ? owner : null;
  const onGithub = other && d?.github_tickets ? githubProgress(other.login, d.github_tickets) : null;
  const progress = !spec ? null : onGithub ? { done: onGithub.done, total: onGithub.total } : tickets ? { done: tickets.filter((x) => x.state === "closed").length, total: tickets.length } : specProgress(t, all);
  const parent = !spec && t.parent_id ? all.find((x) => x.id === t.parent_id) : undefined;
  const relation = progress?.total ? `${progress.done} of ${progress.total} ticket${progress.total === 1 ? "" : "s"} done` : parent ? `Part of ${parent.title}` : null;
  const facts = [t.project || null, ownerFact(owner), relation].filter(Boolean).join(" · ");
  const action = deliverable ? issueCardAction(d, !!other) : null;
  const waiting = action === "start";
  const groups = startGroups(d);
  // One error line for the card: the last action's.
  const run = (a: ReturnType<typeof useAction>, f: () => Promise<unknown>) => {
    for (const x of actions) x.setError(null);
    return a.run(f);
  };
  const go = (g = group) => {
    // The group choice stays open while it starts, its group breathing.
    setAsk((was) => (was === "group" ? was : null));
    run(start, async () => {
      try {
        // Refused, the card may have read it before it started elsewhere: read it again, so the button that
        // applies (Resume, Reopen delivery) shows beside the refusal, as Resume and Reopen do.
        latest.set(await api.startIssueDelivery(t.id, g ?? undefined).catch((e) => {
          reload();
          throw e;
        }));
      } finally {
        setAsk(null);
      }
    });
  };
  // Resume and Reopen delivery answer with the Delivery: only the state line changes after. Refused, the card read a
  // state that moved on: it reads it again, so the button that applies shows beside the refusal.
  const act = (a: ReturnType<typeof useAction>, call: typeof api.resumeIssueDelivery) => () =>
    void run(a, async () => {
      latest.set(await call(t.id).catch((e) => {
        reload();
        throw e;
      }));
    });
  const acts = {
    pause: () => {},
    resume: act(resume, api.resumeIssueDelivery),
    reopen: act(reopen, api.reopenIssueDelivery),
    pending: { pause: false, resume: resume.busy, reopen: reopen.busy },
    busy: actions.some((x) => x.busy),
  };
  // Skip design on a standalone ticket (or on a spec, every ticket that waits): it answers with the Delivery, so the wait
  // goes and the state line shows it. Refused, the card read a state that moved on: it reads it again.
  const skipDesign = async () => {
    latest.set(await api.skipIssueDesign(t.id).catch((e) => {
      reload();
      throw e;
    }));
    announceIssueDelivery(t);
  };
  const next = (g: string | null) => {
    setGroup(g);
    const step = startStep(d, g);
    if (step === "start") go(g);
    else setAsk(step);
  };
  return (
    <ComponentFrame className="relative px-4 py-3" data-issue-card={t.id}>
      <div className="flex flex-wrap items-center gap-x-2 gap-y-1 font-mono text-[11px]">
        <CircleDot className={cx("size-3.5", toneText(taskStatus(t.status).tone))} />
        <TaskStatus status={t.status} />
        <span className="text-fg-3">{spec ? "Spec" : "Ticket"}</span>
        {t.github && <span className="text-fg-3">{t.github.repo}</span>}
      </div>
      <Link to={`/issues/${t.id}`} onClick={onClick} className="mt-1 block text-[14px] font-medium text-fg after:absolute after:inset-0 after:content-[''] hover:underline">
        {/* #1159: `#number title` is the link, as on pull request cards. */}
        {t.github && <span className="font-mono text-fg-3">#{t.github.number} </span>}
        {t.title || "Untitled"}
      </Link>
      {facts && <div className="mt-0.5 text-[12.5px] text-fg-3">{facts}</div>}
      {/* The button that applies, then the live state line: plain text, the card already opens the issue. Only the
          buttons sit above the card's link. */}
      {((waiting && !ask) || (action && action !== "start") || (deliverable && d?.started)) && (
        <div className="mt-2.5 flex flex-wrap items-center gap-x-2.5 gap-y-1.5">
          {waiting && !ask && (
            <ActionButton
              ref={startRef}
              className="relative z-10"
              icon={<Play className="size-3.5" />}
              pending={start.busy}
              pendingLabel={startDeliveryLabel(true)}
              onClick={() => next(null)}
            >
              {startDeliveryLabel(false)}
            </ActionButton>
          )}
          {action && action !== "start" && d && <DeliveryButtons d={d} a={acts} pause={false} className="relative z-10" />}
          {deliverable && d?.started && <DeliveryStateLine live={d} />}
        </div>
      )}
      {d?.design_wait && !other && (
        <div className="relative z-10 mt-2.5">
          {/* Only the design holds it: the state line above says who waits, so only the buttons show. */}
          <DesignWait wait={d.design_wait} spec={t.github?.number} started={!!d.started} standalone={!spec} onSkip={alone || deliverable ? skipDesign : undefined} text={!(d.design_wait.holds && deliverable && d.started)} />
        </div>
      )}
      {waiting && ask === "group" && groups && (
        <div className="relative z-10 mt-2.5">
          <GroupChoice
            project={t.project}
            groups={groups}
            what={spec ? "spec" : "ticket"}
            picked={group}
            pending={start.busy}
            onPick={next}
            onCancel={() => {
              setAsk(null);
              setRefocus((n) => n + 1);
            }}
          />
        </div>
      )}
      {waiting && ask === "warn" && !!d?.waits_on?.length && (
        <div className="relative z-10">
          <StartWarning waits={d.waits_on} onStart={() => go()} startPending={start.busy} onCancel={() => setAsk(null)} onStarted={reload} />
        </div>
      )}
      {actions.some((a) => a.error) && <div className="relative z-10"><ErrorLine error={actions.map((a) => a.error).find(Boolean)} /></div>}
    </ComponentFrame>
  );
}
