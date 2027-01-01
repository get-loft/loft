import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { Link, useLocation, useNavigate, useSearchParams } from "react-router";
import { ArrowRight, Check, ExternalLink, Inbox, Palette, Play, Send, SkipForward, X } from "lucide-react";
import { api } from "../lib/api";
import { useLiveConnection, useServerEvents, type ServerEvent } from "../lib/events";
import { cx } from "../lib/format";
import { isTyping } from "../lib/shortcuts";
import { ActionButton } from "../components/ActionButton";
import { Branches } from "../components/Branches";
import { ErrorLine } from "../components/Callout";
import { ConfirmDialog } from "../components/Dialog";
import { toast } from "../components/FloatingBar";
import { HelperCode } from "../components/HelperCode";
import { LoftFlowProposal } from "../components/LoftFlowProposal";
import { useMergeConfirm } from "../components/MergeConfirm";
import { NeedsYouHead, UrgencyDot } from "../components/NeedsYouHead";
import { Count, PageHeader } from "../components/PageHeader";
import { useAgents } from "../hooks/lists";
import { useLiveWork } from "../hooks/useLiveWork";
import { errorText, useAction } from "../lib/useAction";
import { doneText } from "../lib/forYou";
import { CODE_SECONDS } from "../lib/heavyJobs";
import { answerBody, answerDraft, approvesText, beingLookedAt, callLook, clearAll, clearTitle, closeTarget, escCloses, freshAfter, headline, itemView, opensPrimary, reloadsOn, runningLine, savedRule, unseenIds, type NeedsYouAction, type NeedsYouItem, type NeedsYouList } from "../lib/needsYou";
import { ThumbScroll } from "../components/ScrollThumb";
import { DismissDialog, FixDialog } from "./FollowUpPanel";
import { CodeBlock } from "./agents/Components";


/** One item: why it waits, its text, where to act and what can be sent from here. One seen before this visit is less
 * prominent; its Done check takes it out of the list. `onMerge`: Merge asks first (`useMergeConfirm`). `picked`:
 * the item a link opened (`?item=<id>`), scrolled to and ringed. */
export function ItemCard({ item, fresh, onDone, onMerge, picked = false }: { item: NeedsYouItem; fresh: boolean; onDone: () => void; onMerge: (item: NeedsYouItem) => void; picked?: boolean }) {
  const ref = useRef<HTMLLIElement>(null);
  useEffect(() => {
    if (picked) ref.current?.scrollIntoView?.({ block: "center" });
  }, [picked]);
  const view = itemView(item, window.location.hostname);
  // A comment's "Edit and approve" starts from the comment, as on the iPhone and the Mac: its box is never a reply.
  const draft = view.answer ? answerDraft(view.answer) : "";
  // A Kill's description is Loft's reading of the processes it stops (needs_you.rs permission_command), not the
  // agent's words: a second line in the command's box, as on the chat card.
  const processes = item.type === "permission" && item.tool === "Kill" ? item.description : null;
  const act = useAction();
  // Which button is working, by kind and label: the list of calls is the item's.
  const [doing, setDoing] = useState<string | null>(null);
  const keyOf = (a: NeedsYouAction) => `${a.kind}:${a.label}`;
  const busy = act.busy;
  const [msg, setMsg] = useState<string | null>(null);
  const [answering, setAnswering] = useState(false);
  const [answer, setAnswer] = useState("");
  // The comment being edited is on screen whole: its box is as tall as its text, so the page scrolls, never the box,
  // and Approve comes after the last line. Fitted again as it is typed in and when the box changes width (a resize, a
  // rotation, a zoom) or the fonts load.
  const editor = useRef<HTMLTextAreaElement>(null);
  useLayoutEffect(() => {
    const el = editor.current;
    if (!el || !draft || !answering) return;
    const fit = () => {
      // "auto" first, to read the text's own height. The form keeps its height meanwhile: a page that gets shorter for
      // a moment loses its scroll position, on every key.
      const form = el.form;
      if (form) form.style.minHeight = `${form.offsetHeight}px`;
      el.style.height = "auto";
      el.style.height = `${el.scrollHeight + el.offsetHeight - el.clientHeight}px`;
      if (form) form.style.minHeight = "";
    };
    fit();
    let width = el.clientWidth;
    const seen = new ResizeObserver(() => {
      if (el.clientWidth === width) return;
      width = el.clientWidth;
      fit();
    });
    seen.observe(el);
    document.fonts?.ready.then(fit);
    return () => seen.disconnect();
  }, [answer, answering, draft]);
  // A Follow-up's Dismiss asks why first, and its Fix in this Delivery which spec, in the dialogs of its page.
  const [dismissing, setDismissing] = useState(false);
  const [fixing, setFixing] = useState(false);

  const send = (a: NeedsYouAction, body?: Record<string, unknown>, done?: string) => {
    setMsg(null);
    setDoing(keyOf(a));
    act.run(async () => {
      const r = await api.needsYouCall(a, body);
      // The Designer is in another grill: nothing started.
      if (a.kind === "ui_grill" && r.busy) throw new Error(`${item.agent?.name ?? "The Designer"} is in another grill: press UI grill again once it ends.`);
      setAnswer("");
      setAnswering(false);
      // A reply on an issue nobody works on stays a note there.
      if (a.kind === "answer" && "delivered_to" in r && r.delivered_to === null) setMsg("Kept as a note on the issue: no agent is on it.");
      else if (done) setMsg(done);
      onDone();
    });
  };
  const pending = (a: NeedsYouAction | undefined) => busy && !!a && doing === keyOf(a);

  return (
    <li
      ref={ref}
      className={cx("panel flex gap-3 p-4 transition-opacity", !fresh && !picked && "opacity-60 hover:opacity-100 focus-within:opacity-100", picked && "ring-1 ring-fg-3")}
      data-needs-you={item.type}
      data-picked={picked || undefined}
      data-seen={!fresh}
    >
      <UrgencyDot item={item} />
      <div className="min-w-0 flex-1 space-y-2">
        <NeedsYouHead item={item} fresh={fresh} />
        <p className="whitespace-pre-line text-[13px] text-fg-2 [overflow-wrap:anywhere]">{item.reason}</p>
        {item.branches && <Branches from={item.branches.from} into={item.branches.into} wrap className="font-mono text-[11px] text-fg-3" />}
        {/* A change to the CI recipe: what Approve makes count, whole, never cut. */}
        {item.diff && <CodeBlock code={item.diff.text} language="diff" file={item.diff.file} whole />}
        {view.command && (
          // Whole, never scrolled: what's allowed is all on screen, above the buttons.
          <div role="group" aria-label="Command" className="whitespace-pre-wrap rounded-lg border border-line bg-white/[0.03] px-3 py-2 font-mono text-[12px] text-fg [overflow-wrap:anywhere]" data-needs-you-command>
            $ {view.command}
            {processes && <span className="block break-words text-fg-3">{processes}</span>}
          </div>
        )}
        {view.command && item.description && !processes && <p className="whitespace-pre-wrap text-[13px] text-fg-2 [overflow-wrap:anywhere]">{item.description}</p>}
        {item.type === "helper_mac" && <HelperCode code={item.text} left={CODE_SECONDS - item.age_seconds} read={item} />}
        {item.text && !view.command && approvesText(item) && item.type !== "helper_mac" && (
          // What Allow or Approve lets through (a URL, a file, a tool's input, the comment Loft will post): whole and
          // on screen above the buttons, as a command is.
          <div className="whitespace-pre-wrap rounded-lg border border-line bg-white/[0.03] px-3 py-2 text-[12.5px] text-fg [overflow-wrap:anywhere]" data-needs-you-text>
            {item.text}
          </div>
        )}
        {item.text && !view.command && !approvesText(item) && (
          <details className="group">
            <summary className="cursor-pointer select-none font-mono text-[11px] text-fg-3 hover:text-fg">Details</summary>
            <div className="mt-2 max-h-72 overflow-y-auto whitespace-pre-wrap rounded-lg border border-line bg-white/[0.03] px-3 py-2 text-[12.5px] text-fg-2 [overflow-wrap:anywhere]">{item.text}</div>
          </details>
        )}
        <div className="flex flex-wrap items-center gap-2">
          {/* While the comment is being edited, the one Approve on the card is the box's: it posts what the box holds. */}
          {view.calls.filter((a) => !(answering && draft && a.kind === "approve")).map((a) => {
            const look = callLook(a);
            const saves = savedRule(a);
            return (
              <ActionButton
                key={keyOf(a)}
                type="button"
                variant={look.variant}
                className={cx(look.icon && "hit-44", look.breathe && pending(a) && "animate-breathe", saves && "max-w-full rounded-2xl text-left")}
                icon={look.icon === "palette" ? <Palette className="size-3.5" /> : look.icon === "skip" ? <SkipForward className="size-3.5" /> : look.icon === "play" ? <Play className="size-3.5" /> : undefined}
                pending={pending(a)}
                pendingLabel={look.pendingLabel}
                disabled={busy}
                data-needs-you-call={a.kind}
                onClick={() => (a.kind === "merge" ? onMerge(item) : send(a, undefined, look.says ? `${a.label}: sent.` : undefined))}
              >
                {saves ? (
                  // The rule is part of the button, so a screen reader reads both; a long one wraps, never cut.
                  <span className="min-w-0">
                    {saves.label} <span className="font-mono text-[12px] [overflow-wrap:anywhere]" data-needs-you-rule>{saves.rule}</span>
                  </span>
                ) : (
                  a.label
                )}
              </ActionButton>
            );
          })}
          {view.fixFollowUp && item.task_id && (
            <button type="button" className="btn" disabled={busy} data-needs-you-call={view.fixFollowUp.kind} onClick={() => setFixing(true)}>
              {view.fixFollowUp.label}
            </button>
          )}
          {view.dismissFollowUp && item.task_id && (
            <button type="button" className="btn-ghost inline-flex items-center gap-1.5 text-[12.5px]" disabled={busy} data-needs-you-call={view.dismissFollowUp.kind} onClick={() => setDismissing(true)}>
              <X className="size-3.5" /> {view.dismissFollowUp.label}
            </button>
          )}
          {view.answer && !answering && (
            <button
              type="button"
              className="btn"
              disabled={busy}
              onClick={() => {
                // "Edit and approve" edits the comment itself, each time from the comment: what is sent is posted in
                // its place. A reply keeps what was typed.
                setAnswer((typed) => draft || typed);
                setAnswering(true);
              }}
            >
              {view.answer.label}
            </button>
          )}
          {view.open.map((o) =>
            "to" in o.place ? (
              <Link key={o.place.to} to={o.place.to} className={cx(opensPrimary(item.type) ? "btn-primary" : "btn-ghost", "text-[12.5px]")}>
                {o.label}
              </Link>
            ) : (
              <a key={o.place.href} href={o.place.href} target="_blank" rel="noreferrer" className={cx(opensPrimary(item.type) ? "btn-primary" : "btn-ghost", "inline-flex items-center gap-1 text-[12.5px]")}>
                {o.label} <ExternalLink className="size-3" />
              </a>
            ),
          )}
          {view.dismiss && (
            <ActionButton
              type="button"
              variant="secondary"
              className="ml-auto inline-flex items-center gap-1.5 text-[12.5px] hover:border-good/50 hover:text-good"
              title="Done: take it off the list"
              data-needs-you-done
              icon={<Check className="size-3.5" />}
              pending={pending(view.dismiss)}
              pendingLabel="Saving…"
              disabled={busy}
              onClick={() => send(view.dismiss!)}
            >
              {view.dismiss.label}
            </ActionButton>
          )}
        </div>
        {view.answer && answering && (
          <form
            // A comment's editor takes the card's width, with its buttons under it: beside them it is a few words wide
            // on a phone.
            className={draft ? "space-y-2" : "flex items-end gap-2"}
            onSubmit={(e) => {
              e.preventDefault();
              if (answer.trim()) send(view.answer!, answerBody(view.answer!, answer.trim()), draft ? "Approved." : "Sent.");
            }}
          >
            <textarea
              ref={editor}
              autoFocus
              rows={2}
              value={answer}
              onChange={(e) => setAnswer(e.target.value)}
              aria-label={draft ? "The comment to post" : undefined}
              placeholder={draft ? "The comment to post" : item.agent ? `Reply to ${item.agent.name}` : "Your reply"}
              className={cx("min-w-0 rounded-lg border border-line bg-ink-900 px-3 py-2 text-[13px] outline-none focus:border-line-strong", draft ? "block w-full resize-none" : "flex-1 resize-y")}
            />
            <div className={draft ? "flex items-center gap-2" : "contents"}>
              <ActionButton type="submit" icon={<Send className="size-3.5" />} pending={pending(view.answer)} pendingLabel={draft ? "Approving…" : "Sending…"} disabled={busy || !answer.trim()}>
                {draft ? "Approve" : "Send"}
              </ActionButton>
              <button type="button" className="btn-ghost text-[12px]" onClick={() => setAnswering(false)}>
                Cancel
              </button>
            </div>
          </form>
        )}
        {msg && <p className="text-[12px] text-good">{msg}</p>}
        <ErrorLine error={act.error} />
        {dismissing && item.task_id && <DismissDialog id={item.task_id} onClose={() => setDismissing(false)} onDismissed={onDone} />}
        {fixing && item.task_id && <FixDialog id={item.task_id} onClose={() => setFixing(false)} onFixed={onDone} onRefused={onDone} />}
      </div>
    </li>
  );
}

/** Closes Needs you: back to the page it was opened from, or home when it was opened by its URL. The top bar's icon, the
 * X and Esc all use it. */
export function useCloseNeedsYou(): () => void {
  const navigate = useNavigate();
  const { key } = useLocation();
  return useCallback(() => {
    if (closeTarget(key) === "back") navigate(-1);
    else navigate("/", { replace: true });
  }, [key, navigate]);
}

/** The title's counts: how many are new and how many in all, or that none is new. */
function NeedsYouCounts({ total, fresh }: { total: number; fresh: number }) {
  if (fresh === 0) return <Count>{headline(total, 0)}</Count>;
  return (
    <>
      <Count tone="accent">{fresh} new</Count>
      <Count>{total} in all</Count>
    </>
  );
}

/** The empty list: nothing waits, what the agents are doing instead, and a way to watch them. */
export function NothingNeedsYou() {
  const { items: agents, failed } = useAgents();
  const { work, err } = useLiveWork(agents);
  return (
    <div className="panel flex flex-col items-center gap-2 px-5 py-12 text-center">
      <Inbox className="size-6 text-fg-3" />
      <p className="text-[13.5px] font-medium text-fg">Nothing needs you.</p>
      <p className="text-[12px] text-fg-3">Questions, permissions, stalled Deliveries and anything else waiting on you show up here.</p>
      {agents && work ? (
        <p className="mt-2 font-mono text-[11px] text-fg-3">{runningLine(agents.filter((a) => a.running).length, work.deliveries.filter((d) => ["running", "final_review", "final_fixes"].includes(d.state)).length)}</p>
      ) : failed || err ? null : (
        // A failed read draws no line: it would load for ever.
        <span className="skeleton mt-2 h-3 w-48 rounded-md" aria-label="Loading what's running" />
      )}
      <Link to="/live" className="inline-flex items-center gap-1.5 text-[12.5px] text-accent hover:underline">
        See what they are doing <ArrowRight className="size-3.5" />
      </Link>
    </div>
  );
}

/** Needs you: everything waiting on the user, the same list the iPhone gets, kept live. */
export default function NeedsYouPage() {
  const live = useLiveConnection();
  const picked = useSearchParams()[0].get("item");
  const close = useCloseNeedsYou();
  const closeRef = useRef(close);
  closeRef.current = close;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const dialogOpen = !!document.querySelector('[role="dialog"]');
      if (!escCloses({ key: e.key, defaultPrevented: e.defaultPrevented, isComposing: e.isComposing, typing: isTyping(e.target), dialogOpen })) return;
      e.preventDefault();
      closeRef.current();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
  const [list, setList] = useState<NeedsYouList | null>(null);
  const [err, setErr] = useState<string | null>(null);
  // The ids Clear all was opened with: what the confirm names and sends, whatever arrives while it is open.
  const [confirming, setConfirming] = useState<string[] | null>(null);
  const clearing = useAction();
  // Unseen when they appeared during this visit: shown as new until the page closes, though marked seen at once.
  const [fresh, setFresh] = useState<Set<string>>(new Set());
  const shown = useRef<string[]>([]);
  const toMark = useRef<string[]>([]);
  // What's on screen counts as seen everywhere, but not while the tab is in the background or its window lacks focus.
  const markSeen = useCallback(() => {
    if (!beingLookedAt(document) || toMark.current.length === 0) return;
    const ids = toMark.current;
    toMark.current = [];
    api.needsYouSeen(ids).catch(() => (toMark.current = [...ids, ...toMark.current]));
  }, []);
  const load = useCallback(() => {
    api
      .needsYouList()
      .then((l) => {
        shown.current = l.items.map((i) => i.id);
        setList(l);
        setFresh((f) => freshAfter(f, l.items));
        toMark.current = unseenIds(l.items);
        markSeen();
        setErr(null);
      })
      .catch((e) => setErr(errorText(e)));
  }, [markSeen]);
  useEffect(() => {
    document.addEventListener("visibilitychange", markSeen);
    window.addEventListener("focus", markSeen);
    return () => {
      document.removeEventListener("visibilitychange", markSeen);
      window.removeEventListener("focus", markSeen);
    };
  }, [markSeen]);
  // Events sent while offline are lost: reload on each (re)connect.
  useEffect(() => {
    if (live) load();
  }, [live, load]);
  useEffect(load, [load]);
  const merged = () => {
    toast(doneText("merge"));
    load();
  };
  const merge = useMergeConfirm(list?.items, merged, load);
  useServerEvents(
    useCallback(
      (e: ServerEvent) => {
        if (e.type === "resync" || (e.type === "needs_you" && reloadsOn(shown.current, e.ids))) load();
      },
      [load],
    ),
  );

  return (
    <ThumbScroll frame="h-full">
      <div className="mx-auto flex w-full max-w-[900px] flex-col gap-4 px-4 pb-5 sm:px-5">
        {/* The header keeps its own space under it: no gap after it. */}
        <div className="-mb-4">
          <PageHeader
            title="Needs you"
            counts={list && list.count > 0 && <NeedsYouCounts total={list.count} fresh={list.items.filter((i) => fresh.has(i.id)).length} />}
            subtitle="Questions, permissions and stalled Deliveries that wait for you. An item leaves the list when you answer it or mark it done."
            actions={list && clearAll(list.items).clear > 0 && (
              <button type="button" className="btn-ghost inline-flex items-center gap-1.5 whitespace-nowrap text-[12.5px] max-md:-ml-2.5" data-needs-you-clear-all onClick={() => setConfirming(clearAll(list.items).ids)}>
                <Check className="size-3.5" /> Mark all done
              </button>
            )}
          />
        </div>
        {confirming && (
          <ConfirmDialog
            title={clearTitle(confirming.length)}
            body="Each one is marked Done and leaves the list, on every device."
            confirmLabel="Mark all done"
            pendingLabel="Saving…"
            pending={clearing.busy}
            error={clearing.error}
            onConfirm={() =>
              clearing.run(async () => {
                await api.needsYouClearAll(confirming);
                setConfirming(null);
                load();
              })
            }
            onClose={() => setConfirming(null)}
          />
        )}
        {merge.dialog}
        {err && <p className="text-[12.5px] text-bad">Couldn't load Needs you: {err}</p>}
        {list && list.items.length === 0 && <NothingNeedsYou />}
        {list && list.items.length > 0 && (
          <ul className="flex flex-col gap-2.5">
            {list.items.map((i) =>
              i.type === "loftflow" && i.loftflow ? <LoftFlowProposal key={i.id} item={i} fresh={fresh.has(i.id)} onDone={load} /> : <ItemCard key={i.id} item={i} fresh={fresh.has(i.id)} onDone={load} onMerge={merge.ask} picked={i.id === picked} />,
            )}
          </ul>
        )}
      </div>
    </ThumbScroll>
  );
}
