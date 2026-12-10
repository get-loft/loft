import { useEffect, useLayoutEffect, useRef, useState } from "react";
import Markdown from "react-markdown";
import remarkGfm from "remark-gfm";
import { AppWindow, Check, CornerDownLeft, CornerDownRight, Maximize2, MessageCircle, Send, Sparkles, Wand2 } from "lucide-react";
import { MD_CODE } from "./Components";
import { api, grillError, type GrillQuestion, type GrillSession, type Message } from "../../lib/api";
import { cx } from "../../lib/format";
import { NOTE_DRAFT, clearAnswerDrafts } from "../../lib/draft";
import { AttachmentTile } from "../../components/AttachmentTile";
import { questionAnchor } from "../../lib/interview";
import { chipChosen, tapChip } from "../../lib/optionChips";
import { isHtml, optionPreview, previewItems, previewWidth, questionPreview, type Previewed } from "../../lib/previews";
import { ImageViewer } from "../../components/ImageViewer";
import { ActionButton } from "../../components/ActionButton";
import { ErrorLine } from "../../components/Callout";
import { HtmlFull, HtmlThumb } from "./HtmlPreview";
import { useAction } from "../../lib/useAction";
import { RoundNote, sendRound } from "./RoundNote";
import { useDraftField } from "./useDraftField";

/** A question's answer as it was sent: `state` is answered, discuss, decided or carried (sent unanswered). */
type SentAnswer = { state: string; text?: string | null; accepted?: boolean; images?: string[] };
type Posted = Pick<GrillQuestion, "id" | "text" | "recommendation" | "from_round" | "preview" | "option_previews" | "html_preview" | "option_html_previews" | "preview_width"> & { options?: string[]; sent?: SentAnswer };

/**
 * A round the agent posted (`meta.grill.role == "round"`). The round waiting for answers shows as cards
 * with Accept and an answer field, fed by the live session; earlier rounds show their questions read-only, and a sent
 * one (`meta.grill.sent`) each answer under its question and the Round note last. Rounds sent before Loft recorded
 * answers on them, and ones ended or replaced unsent, show only their questions.
 */
export function GrillRound({ m, agentId, session }: { m: Message; agentId: string; session: GrillSession | null }) {
  const g = m.meta?.grill ?? {};
  const open = !!session && session.session_id === g.session_id && session.round === g.round && !session.waiting && session.state !== "ended";
  const posted: Posted[] = g.questions ?? [];
  const live = open ? (session?.questions ?? []) : [];
  const sending = useAction();
  // A round that was sent, ended or followed by another keeps no answer Drafts. Unknown while the session loads.
  const closed = !!session && !open;
  const postedIds = posted.map((q) => q.id).join("\n");
  useEffect(() => {
    if (closed && g.session_id && g.round != null) clearAnswerDrafts(g.session_id, g.round, [...postedIds.split("\n"), NOTE_DRAFT]);
  }, [closed, g.session_id, g.round, postedIds]);

  const send = () => {
    if (!session) return;
    return sending.run(() => sendRound(session));
  };

  const answered = live.filter((q) => q.state !== "open").length;
  const sent = !open && !!g.sent;
  const note: { text: string; images: string[] } | null = sent ? (g.note ?? null) : null;
  return (
    <div className="pl-9">
      <div className={cx("rounded-2xl border p-4", open ? "border-accent/25 bg-accent/[0.04]" : "border-line bg-ink-900/60")}>
        <div className="mb-3 flex items-center gap-2 font-mono text-[10.5px] uppercase tracking-wider text-fg-3">
          <span className={open ? "text-accent" : undefined}>Round {g.round}</span>
          {g.topic && <span className="truncate normal-case tracking-normal">· {g.topic}</span>}
          {sent && (
            <span className="ml-auto shrink-0 text-[11px] normal-case tracking-normal">
              {posted.filter((q) => q.sent && q.sent.state !== "carried").length} of {posted.length} answered
            </span>
          )}
        </div>
        <div className={sent ? "divide-y divide-line [&>*]:py-[9px] [&>*:first-child]:pt-0 [&>*:last-child]:pb-0" : "space-y-3"}>
          {open
            ? live.map((q, i) => <QuestionCard key={q.id} n={i + 1} q={q} agentId={agentId} sessionId={session!.session_id} round={g.round} />)
            : posted.map((q, i) => <PostedQuestion key={q.id} n={i + 1} q={q} agentId={agentId} sent={sent} />)}
          {note && (
            <div data-round-note>
              <div className="mb-1 font-mono text-[10.5px] uppercase tracking-wider text-fg-3">Anything else?</div>
              {note.text && <div className="whitespace-pre-wrap [overflow-wrap:anywhere] text-[13.5px] text-fg">{note.text}</div>}
              <Thumbs agentId={agentId} images={note.images ?? []} caption="Round note" of="the Round note" />
            </div>
          )}
        </div>
        {open && (
          <div className="mt-4 border-t border-line pt-3">
            <RoundNote agentId={agentId} sessionId={session!.session_id} round={g.round} />
          </div>
        )}
        {open && (
          <div className="mt-3 flex items-center gap-3">
            <span className="flex-1 font-mono text-[11px] text-fg-3">
              {answered} of {live.length} answered{answered < live.length ? " · unanswered ones come back next round" : ""}
            </span>
            <ActionButton icon={<Send className="size-3.5" />} pending={sending.busy} pendingLabel="Sending…" onClick={send}>
              Send round
            </ActionButton>
          </div>
        )}
        <ErrorLine error={sending.error && grillError(sending.error)} className="mt-2" />
      </div>
    </div>
  );
}

/** A question's previews and the full-screen viewer they open, flipping through all of the question's. An HTML one
 * shows there at the width it was designed at. */
function usePreviews(agentId: string, n: number, q: Previewed) {
  const [at, setAt] = useState<number | null>(null);
  const items = previewItems(q);
  const width = previewWidth(q);
  const images = items.map((it) => {
    const src = api.uploadUrl(agentId, it.file);
    const caption = it.option == null ? `Question ${n}` : `Question ${n} · ${it.option}`;
    if (!isHtml(it.file)) return { src, caption };
    return { src, caption, width, page: (scale: number) => <HtmlFull src={src} width={width} scale={scale} title={`${caption}, HTML preview`} /> };
  });
  return {
    /** Opens the question's own preview (null) or option `option`'s. */
    open: (option: string | null) => setAt(Math.max(0, items.findIndex((it) => it.option === option))),
    src: (file: string) => api.uploadUrl(agentId, file),
    width,
    viewer: at != null && images.length > 0 && <ImageViewer images={images} start={at} onClose={() => setAt(null)} />,
  };
}

/** A preview's thumbnail, an image or an HTML page by its file; the HTML one takes `htmlClassName` and is cut at
 * `cut` when given. */
function PreviewThumb({ file, previews, label, onOpen, className, imgClassName, htmlClassName, cut }: { file: string; previews: ReturnType<typeof usePreviews>; label: string; onOpen: () => void; className?: string; imgClassName?: string; htmlClassName?: string; cut?: number }) {
  return isHtml(file) ? (
    <HtmlThumb src={previews.src(file)} width={previews.width} label={label} onOpen={onOpen} className={htmlClassName ?? className} cut={cut} />
  ) : (
    <Thumb src={previews.src(file)} label={label} onOpen={onOpen} className={className} imgClassName={imgClassName} />
  );
}

/** A preview thumbnail: tapping it opens the viewer. Hidden if its file is gone (the chat history was cleared). Its
 * border and corners come from `className`. */
function Thumb({ src, label, onOpen, className, imgClassName }: { src: string; label: string; onOpen: () => void; className?: string; imgClassName?: string }) {
  const [gone, setGone] = useState(false);
  if (gone) return null;
  return (
    <button
      type="button"
      onClick={onOpen}
      aria-label={label}
      title={label}
      className={cx("relative overflow-hidden bg-ink-950 align-top transition-colors", className)}
    >
      <img src={src} alt="" loading="lazy" onError={() => setGone(true)} className={imgClassName} />
      <Maximize2 className="absolute bottom-1 right-1 size-3.5 text-white opacity-80 drop-shadow" aria-hidden />
    </button>
  );
}

/** An HTML preview in a past round: a link that opens it full, with no live frame. */
function PreviewLink({ text, label, onOpen }: { text: string; label: string; onOpen: () => void }) {
  return (
    <button type="button" className="msg-act" onClick={onOpen} aria-label={label} title={label}>
      <AppWindow className="size-3.5 shrink-0" aria-hidden />
      {text}
    </button>
  );
}

/** A question of a round already sent or followed by another, read-only, with its previews: images as thumbnails,
 * HTML ones as links. In a `sent` round its text is cut to two lines and its answer shows under it. */
function PostedQuestion({ n, q, agentId, sent }: { n: number; q: Posted; agentId: string; sent: boolean }) {
  const previews = usePreviews(agentId, n, q);
  const options = (q.options ?? []).map((o, i) => ({ o, file: optionPreview(q, i) })).filter((x) => x.file);
  const own = questionPreview(q);
  const text = <Markdown remarkPlugins={[remarkGfm]} components={MD_CODE}>{`${n}. ${q.text}`}</Markdown>;
  return (
    <div className="text-[13.5px]">
      {sent ? <ClampedText>{text}</ClampedText> : <div className="prose-chat text-fg-2">{text}</div>}
      {own &&
        (isHtml(own) ? (
          <div className="ml-4 mt-1">
            <PreviewLink text="Preview" label={`Open question ${n}'s preview full screen`} onOpen={() => previews.open(null)} />
          </div>
        ) : (
          <Thumb src={previews.src(own)} label={`Open question ${n}'s preview full screen`} onOpen={() => previews.open(null)} className="rounded-lg border border-line hover:border-white/25 ml-4 mt-1.5 inline-block" imgClassName="max-h-32 max-w-full object-contain" />
        ))}
      {options.length > 0 && (
        <div className="ml-4 mt-1.5 flex flex-wrap items-start gap-2">
          {options.map(({ o, file }) =>
            isHtml(file!) ? (
              <PreviewLink key={o} text={o} label={`Open option ${o}'s preview full screen`} onOpen={() => previews.open(o)} />
            ) : (
            <div key={o} className="w-24">
              <Thumb src={previews.src(file!)} label={`Open option ${o}'s preview full screen`} onOpen={() => previews.open(o)} className="block h-16 w-24 rounded-lg border border-line hover:border-white/25" imgClassName="size-full object-cover object-top" />
              <div className="mt-0.5 truncate text-[11.5px] text-fg-3" title={o}>{o}</div>
            </div>
            ),
          )}
        </div>
      )}
      {sent ? <SentAnswerRow q={q} agentId={agentId} n={n} /> : <div className="mt-0.5 pl-4 text-[12.5px] text-fg-3">Recommended: {q.recommendation}</div>}
      {previews.viewer}
    </div>
  );
}

/** A question's text cut to two lines. When it is longer, it is a button that shows it whole and cuts it again. */
function ClampedText({ children }: { children: React.ReactNode }) {
  const box = useRef<HTMLDivElement>(null);
  const [long, setLong] = useState(false);
  const [whole, setWhole] = useState(false);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el || whole) return;
    // Measured again when the width changes: a narrower window or a rotated phone can make a short question long.
    const measure = () => setLong(el.scrollHeight > el.clientHeight + 1);
    measure();
    const resize = new ResizeObserver(measure);
    resize.observe(el);
    return () => resize.disconnect();
  }, [children, whole]);
  const toggle = () => setWhole((w) => !w);
  return (
    <div
      ref={box}
      data-question-text
      className={cx("prose-chat text-fg-2 [&_li]:my-0! [&_ol]:my-0!", !whole && "line-clamp-2", long && "cursor-pointer rounded-sm focus-visible:outline focus-visible:outline-1 focus-visible:outline-accent")}
      {...(long && {
        role: "button",
        tabIndex: 0,
        "aria-expanded": whole,
        onClick: (e: React.MouseEvent) => !(e.target as HTMLElement).closest("a") && toggle(),
        onKeyDown: (e: React.KeyboardEvent) => {
          if (e.key === "Enter" || e.key === " ") {
            e.preventDefault();
            toggle();
          }
        },
      })}
    >
      {children}
    </div>
  );
}

/** A sent question's answer, with the open round's marks: the recommendation shows only where it became the decision. */
function SentAnswerRow({ q, agentId, n }: { q: Posted; agentId: string; n: number }) {
  const a = q.sent;
  const mark = "inline-flex shrink-0 items-center gap-1 font-mono text-[11.5px]";
  const rec = <div className="mt-0.5 text-[12.5px] text-fg-3">{q.recommendation}</div>;
  let body: React.ReactNode;
  if (a?.state === "answered" && a.accepted) {
    body = (
      <>
        <span className={cx(mark, "text-good")}>
          <Check className="size-3.5" aria-hidden /> Accepted
        </span>
        {rec}
      </>
    );
  } else if (a?.state === "decided") {
    body = (
      <>
        <span className={cx(mark, "text-good")}>
          <Wand2 className="size-3.5" aria-hidden /> Left to the agent
        </span>
        {rec}
      </>
    );
  } else if (a?.state === "answered") {
    body = (
      <div className="flex items-start gap-1.5">
        <CornerDownRight className="mt-0.5 size-3.5 shrink-0 text-fg-3" aria-hidden />
        <span className="sr-only">Your answer: </span>
        <span className="min-w-0 whitespace-pre-wrap [overflow-wrap:anywhere] text-[13px] text-fg">{a.text}</span>
      </div>
    );
  } else if (a?.state === "discuss") {
    body = (
      <div className="flex items-start gap-x-1.5 max-md:flex-wrap">
        <span className={cx(mark, "pt-px text-accent")}>
          <MessageCircle className="size-3.5" aria-hidden /> To discuss
        </span>
        <span className="min-w-0 whitespace-pre-wrap [overflow-wrap:anywhere] text-[13px] text-fg-2">{a.text}</span>
      </div>
    );
  } else {
    body = <span className={cx(mark, "text-fg-3")}>No answer · asked again next round</span>;
  }
  const images = a && ["answered", "discuss"].includes(a.state) ? (a.images ?? []) : [];
  return (
    <div data-answer={a?.state ?? "none"} className="ml-4 mt-1">
      {body}
      <Thumbs agentId={agentId} images={images} caption={`Question ${n} · your answer`} of={`your answer to question ${n}`} />
    </div>
  );
}

/** Images sent with an answer or the Round note: 96x64 thumbnails that open the viewer. `caption` names them in the
 * viewer; `of` in each thumbnail's label. */
function Thumbs({ agentId, images, caption, of }: { agentId: string; images: string[]; caption: string; of: string }) {
  const [at, setAt] = useState<number | null>(null);
  if (images.length === 0) return null;
  const all = images.map((f) => ({ src: api.uploadUrl(agentId, f), caption }));
  return (
    <div className="mt-1.5 flex flex-wrap gap-2">
      {all.map((img, i) => (
        <Thumb key={img.src} src={img.src} label={`Open image ${i + 1} of ${of} full screen`} onOpen={() => setAt(i)} className="block h-16 w-24 rounded-lg border border-line hover:border-white/25" imgClassName="size-full object-cover" />
      ))}
      {at != null && <ImageViewer images={all} start={at} onClose={() => setAt(null)} />}
    </div>
  );
}

/** One question of the open round: its preview, the recommendation with Accept or Decide for me, chips for its options
 * (with their previews), and a field for any other answer, saved as a decision or as a comment to discuss. */
type Doing = "accept" | "decide" | "save" | "discuss";

export function QuestionCard({ n, q, agentId, sessionId, round }: { n: number; q: GrillQuestion; agentId: string; sessionId: string; round: number }) {
  const written = (q.state === "answered" && !q.accepted) || q.state === "discuss";
  // A half-typed answer, with its pasted images, is this question's Draft. A saved answer keeps showing its text
  // and thumbnails, and answers given elsewhere (the app) show here too.
  const savedImages = (q.images ?? []).join("\n");
  const saved = written ? { text: q.answer ?? "", images: savedImages ? savedImages.split("\n") : [] } : undefined;
  const { text: draft, setText: setDraft, attachments, images, pending: uploading, failed, same, error: attachErr, setError: setAttachErr, removeImage, paste, drop, field, mention } =
    useDraftField(agentId, sessionId, round, q.id, "answer", saved);
  const saving = useAction();
  const previews = usePreviews(agentId, n, q);
  const pictured = (q.options ?? []).some((_, i) => optionPreview(q, i));
  // With an HTML option preview the cards go two across (one per row on a phone), the preview above the label.
  const wide = (q.options ?? []).some((_, i) => isHtml(optionPreview(q, i) ?? ""));
  const own = questionPreview(q);
  // Which button the running save came from: it shows the spinner.
  const [doing, setDoing] = useState<Doing | null>(null);
  const busy = saving.busy;

  const run = (what: Doing, f: () => Promise<unknown>) => {
    if (busy) return;
    setDoing(what);
    setAttachErr(null);
    return saving.run(f);
  };
  const pendingOn = (what: Doing) => busy && doing === what;
  // An answer is text, images or both.
  const answer = (text: string, discuss = false, attached: string[] = images, what: Doing = discuss ? "discuss" : "save") => {
    if ((!text.trim() && attached.length === 0) || (attached === images && (uploading || failed))) return;
    run(what, async () => {
      await api.grillAnswer(agentId, sessionId, q.id, text.trim(), discuss, attached);
      if (text === draft && attached === images) clearAnswerDrafts(sessionId, round, [q.id]);
    });
  };

  const empty = !draft.trim() && images.length === 0;
  const wait = failed ? "Remove the image that failed to upload" : uploading ? "Waiting for images to upload" : undefined;
  return (
    <div
      {...drop.handlers}
      data-grill-question={questionAnchor(sessionId, round, q.id)}
      className={cx("rounded-xl border bg-ink-900/70 p-3 transition", drop.dragging ? "border-dashed border-accent/60" : "border-line")}
    >
      {q.from_round != null && <div className="mb-1 font-mono text-[10.5px] uppercase tracking-wider text-fg-3">Still open from round {q.from_round}</div>}
      <div className="prose-chat text-[14px]">
        <Markdown remarkPlugins={[remarkGfm]} components={MD_CODE}>{`${n}. ${q.text}`}</Markdown>
      </div>
      {own && (
        <PreviewThumb file={own} previews={previews} label={`Open question ${n}'s preview full screen`} onOpen={() => previews.open(null)} className="rounded-lg border border-line hover:border-white/25 mt-2 inline-block" imgClassName="max-h-48 max-w-full object-contain" htmlClassName="rounded-lg border border-line hover:border-white/25 mt-2" cut={320} />
      )}
      <div className="mt-2 flex flex-wrap items-center gap-2">
        {/* Up to 14rem wide before the buttons drop below it, never wider than the card. */}
        <div data-recommended className="flex min-w-[min(14rem,100%)] flex-1 items-start gap-1.5 text-[13px] text-fg-2">
          <Sparkles className="mt-0.5 size-3.5 shrink-0 text-accent" />
          <span className="min-w-0 break-words">
            <span className="text-fg-3">Recommended:</span> {q.recommendation}
          </span>
        </div>
        {q.accepted ? (
          <span className="inline-flex items-center gap-1 font-mono text-[11.5px] text-good">
            <Check className="size-3.5" /> Accepted
          </span>
        ) : (
          <ActionButton variant="secondary" className="shrink-0" icon={<Check className="size-3.5" />} pending={pendingOn("accept")} pendingLabel="Accepting…" disabled={busy} onClick={() => answer("Yes", false, [], "accept")}>
            Accept
          </ActionButton>
        )}
        {q.state === "decided" ? (
          <span className="inline-flex items-center gap-1 font-mono text-[11.5px] text-good">
            <Wand2 className="size-3.5" /> Left to the agent
          </span>
        ) : (
          <ActionButton
            variant="ghost"
            className="shrink-0"
            icon={<Wand2 className="size-3.5" />}
            pending={pendingOn("decide")}
            pendingLabel="Deciding…"
            disabled={busy}
            onClick={() => run("decide", () => api.grillCommand(sessionId, "decide", q.id))}
            title="The agent's recommendation becomes the decision"
          >
            Decide for me
          </ActionButton>
        )}
      </div>
      {(q.options ?? []).length > 0 && (
        <div className={cx("mt-2", wide ? "grid grid-cols-2 gap-2 max-md:grid-cols-1" : "flex flex-wrap gap-1.5")} role="group" aria-label={`Options for question ${n}`}>
          {q.options.map((o, i) => {
            const on = chipChosen(draft, o, q.kind, q.options);
            const file = optionPreview(q, i);
            // With previews, every option is a card: its thumbnail opens the viewer and its label fills the answer.
            if (pictured) {
              return (
                <div key={o} className={cx("flex flex-col overflow-hidden rounded-xl border transition-colors", !wide && "w-36", on ? "border-accent/50 bg-accent/10" : "border-line-strong bg-ink-800 hover:border-white/20")}>
                  {/* Two across, the preview is cut at 60% of the card's width. */}
                  {file && (
                    <PreviewThumb file={file} previews={previews} label={`Open option ${o}'s preview full screen`} onOpen={() => previews.open(o)} className={cx("block w-full shrink-0 border-b border-line", wide ? "aspect-[5/3]" : "h-24")} imgClassName="size-full object-cover object-top" />
                  )}
                  {/* The label fills the rest of the card: one without a preview is all label, as tall as its neighbours. */}
                  <button
                    type="button"
                    aria-pressed={on}
                    onClick={() => setDraft(tapChip(draft, o, q.kind, q.options))}
                    title={q.kind === "multi_choice" ? "Adds or removes this option in your answer" : "Puts this answer in the field"}
                    className={cx("flex w-full flex-1 px-2.5 py-1.5 text-left text-[13px] transition-colors", file ? "items-start" : "items-end", on ? "text-accent" : "text-fg-2 hover:text-fg")}
                  >
                    {o}
                  </button>
                </div>
              );
            }
            return (
              <button
                key={o}
                type="button"
                aria-pressed={on}
                onClick={() => setDraft(tapChip(draft, o, q.kind, q.options))}
                title={q.kind === "multi_choice" ? "Adds or removes this option in your answer" : "Puts this answer in the field"}
                className={cx(
                  "rounded-xl border px-3 py-1.5 text-left text-[13px] transition-colors",
                  on ? "border-accent/50 bg-accent/10 text-accent" : "border-line-strong bg-ink-800 text-fg-2 hover:border-white/20 hover:text-fg",
                )}
              >
                {o}
              </button>
            );
          })}
        </div>
      )}
      {attachments.length > 0 && (
        <div className="mt-2 flex flex-wrap gap-2">
          {attachments.map((a) => <AttachmentTile key={a.key} a={a} onRemove={() => removeImage(a.key)} onMissing={() => removeImage(a.key)} />)}
        </div>
      )}
      {mention.menu && <div className="mt-2">{mention.menu}</div>}
      <form
        className="mt-2 flex items-end gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          answer(draft);
        }}
      >
        <textarea
          ref={field}
          rows={1}
          className="input resize-none py-1.5 leading-5"
          placeholder={q.accepted || q.state === "decided" ? "Or answer differently…" : "Your answer, or a comment to discuss…"}
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          // Enter saves, like the chat; Shift+Enter adds a line, and Enter that confirms an IME composition doesn't save.
          onKeyDown={(e) => {
            // While the @ menu is open, Enter picks instead of saving.
            if (mention.onKeyDown(e)) return;
            if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
              e.preventDefault();
              answer(draft);
            }
          }}
          onPaste={paste}
          aria-label={`Answer to question ${n}`}
        />
        {same && q.state === "answered" ? (
          <span className="inline-flex shrink-0 items-center gap-1 font-mono text-[11.5px] text-good">
            <Check className="size-3.5" /> Saved
          </span>
        ) : (
          <ActionButton
            variant="secondary"
            className="shrink-0"
            type="submit"
            icon={<CornerDownLeft className="size-3.5" />}
            pending={pendingOn("save")}
            disabled={busy || empty || uploading || failed}
            aria-label="Save answer"
            title={wait ?? "Save as your answer"}
          />
        )}
        {same && q.state === "discuss" ? (
          <span className="inline-flex shrink-0 items-center gap-1 font-mono text-[11.5px] text-accent">
            <MessageCircle className="size-3.5" /> To discuss
          </span>
        ) : (
          <ActionButton
            variant="secondary"
            className="shrink-0"
            type="button"
            icon={<MessageCircle className="size-3.5" />}
            pending={pendingOn("discuss")}
            pendingLabel={<span className="max-md:hidden">Saving…</span>}
            disabled={busy || empty || uploading || failed}
            onClick={() => answer(draft, true)}
            title={wait ?? "Not a decision: the agent explains and asks again next round"}
          >
            <span className="max-md:hidden">Discuss</span>
          </ActionButton>
        )}
      </form>
      <ErrorLine error={attachErr ?? (saving.error && grillError(saving.error))} className="mt-1.5" />
      {previews.viewer}
    </div>
  );
}
