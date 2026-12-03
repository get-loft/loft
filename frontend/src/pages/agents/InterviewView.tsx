import { useEffect, useRef, useState, type CSSProperties } from "react";
import { useLocation, useNavigate } from "react-router";
import { ArrowLeft, Hourglass, X } from "lucide-react";
import type { Agent, GrillSession } from "../../lib/api";
import { interviewShows } from "../../lib/interview";
import { Dialog } from "../../components/Dialog";
import { GrillBar } from "./GrillBar";
import { QuestionCard } from "./GrillRound";
import { RoundNote } from "./RoundNote";

/**
 * The open interview in a modal over the chat (`?interview=1`), sized like the issue modal and full screen at phone
 * width: the round bar (progress, Send round, Pause, End) and the round's question cards and Round note, the same ones
 * the chat shows, so their Drafts are shared with it. The header is the title and ✕; the round bar is a sticky footer.
 * Esc, Back or ✕ return to the chat, still mounted behind it; it closes by itself when the interview ends, like the app's.
 */
export function InterviewView({ agent, session }: { agent: Agent; session: GrillSession | null }) {
  const navigate = useNavigate();
  const { state } = useLocation();
  const shows = interviewShows(session);
  const aboveKeyboard = useAboveKeyboard();
  // Opened from the chat's button: Back, so the chat's history entry is the one left. A direct link: drop the param.
  const fromChat = !!(state as { fromChat?: boolean } | null)?.fromChat;
  const close = () => (fromChat ? navigate(-1) : navigate(`/agents/${agent.id}`, { replace: true }));
  const closeRef = useRef(close);
  closeRef.current = close;

  // Only an interview seen open here closes the modal: on a direct load the session is still on its way.
  const seen = useRef(false);
  useEffect(() => {
    if (shows !== "none") seen.current = true;
    else if (seen.current) closeRef.current();
  }, [shows]);

  return (
    <Dialog title={`Interview with ${agent.name}`} size="page" className="flex flex-col" onClose={() => closeRef.current()} style={aboveKeyboard}>
      {/* A column, so a short round still puts the footer at the bottom of a full-screen modal (phone width).
          Header and footer opaque, no backdrop blur: a filter would trap the End confirmation's fixed overlay inside them. */}
      <div className="sticky top-0 z-10 shrink-0 border-b border-line bg-ink-950">
        <div className="mx-auto flex max-w-3xl items-start gap-3 px-4 py-3">
          <div className="min-w-0 flex-1">
            <h1 className="truncate text-[13px] text-fg">Interview with {agent.name}</h1>
            {session && shows !== "none" && <p className="mt-0.5 line-clamp-2 text-[13px] text-fg-2" title={session.topic}>{session.topic}</p>}
          </div>
          <button className="btn-ghost -mr-2 size-7 shrink-0 justify-center p-0" onClick={close} aria-label="Close" title="Close (Esc)">
            <X className="size-4" />
          </button>
        </div>
      </div>

      <div className="mx-auto w-full max-w-3xl flex-1 space-y-3 px-4 py-4">
        {shows === "round" && session ? (
          <>
            {(session.questions ?? []).map((q, i) => (
              <QuestionCard key={q.id} n={i + 1} q={q} agentId={agent.id} sessionId={session.session_id} round={session.round!} />
            ))}
            {/* After the questions, as on the chat's round; Send round in the bar above takes it along. */}
            <RoundNote key={`${session.session_id}:${session.round}`} agentId={agent.id} sessionId={session.session_id} round={session.round!} card />
          </>
        ) : shows === "waiting" ? (
          <div className="flex items-center gap-2 py-16 text-[15px] text-fg-3" role="status">
            <Hourglass className="size-4" /> {session?.round == null ? "Preparing questions…" : "Next round…"}
          </div>
        ) : (
          <div className="space-y-3 py-16 text-[15px] text-fg-3">
            <p>No interview is open with {agent.name}.</p>
            <button className="btn" onClick={close}>
              <ArrowLeft className="size-3.5" /> Back to chat
            </button>
          </div>
        )}
      </div>

      {session && shows !== "none" && (
        <div className="sticky bottom-0 z-10 shrink-0 border-t border-line bg-ink-950 pb-[env(safe-area-inset-bottom)]">
          <div className="mx-auto max-w-3xl px-4 py-3">
            <GrillBar session={session} fullScreen />
          </div>
        </div>
      )}
    </Dialog>
  );
}

/**
 * At phone width, where the modal is the whole screen: while the keyboard is up, the box fits the part of the screen
 * above it (the visual viewport), so the sticky footer stays in sight. Browsers otherwise slide the keyboard over a
 * fixed full-height box.
 */
function useAboveKeyboard(): CSSProperties | undefined {
  const [style, setStyle] = useState<CSSProperties>();
  useEffect(() => {
    const vv = window.visualViewport;
    if (!vv) return;
    const phone = window.matchMedia("(max-width: 639px)");
    const fit = () =>
      setStyle(phone.matches && vv.height < window.innerHeight - 1 ? { position: "absolute", left: 0, top: vv.offsetTop, height: vv.height } : undefined);
    vv.addEventListener("resize", fit);
    vv.addEventListener("scroll", fit);
    return () => {
      vv.removeEventListener("resize", fit);
      vv.removeEventListener("scroll", fit);
    };
  }, []);
  return style;
}
