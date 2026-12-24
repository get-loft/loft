import { useState, type ReactNode } from "react";
import { Link } from "react-router";
import { Palette, SkipForward } from "lucide-react";
import { cx } from "../lib/format";
import { api, type DesignWait as Wait } from "../lib/api";
import { useAction } from "../lib/useAction";
import { ActionButton } from "./ActionButton";
import { ErrorLine } from "./Callout";

/** Who waits for the design (the LoftFlow's Design step): how many tickets before Start delivery (on a standalone
 *  ticket's own card, "This ticket"), which ones once it started. "#41 and #42 wait for your design approval". */
export function designWaiting(tickets: string[], started: boolean, standalone = false): string {
  const one = tickets.length === 1;
  const who = started ? (one ? tickets[0] : `${tickets.slice(0, -1).join(", ")} and ${tickets[tickets.length - 1]}`) : standalone ? "This ticket" : `${tickets.length} ticket${one ? "" : "s"}`;
  return `${who} ${one ? "waits" : "wait"} for your design approval`;
}

/** What a card says of tickets waiting for the design: only who waits, and that the team has no Designer when it has
 *  none (`noDesigner`); the buttons beside it say what comes next. */
export function designWaitText(tickets: string[], started: boolean, standalone = false, noDesigner = false): string {
  return `${designWaiting(tickets, started, standalone)}${noDesigner ? ", and the team has no Designer" : ""}.`;
}

/** The UI grill, asking for a Designer and Skip design actions of a design wait: a card that puts the buttons in its
 *  own header ([`DesignWaitButtons`]) holds them, to say their error where it fits. */
export function useDesignWait() {
  const grill = useAction();
  const ask = useAction();
  const skip = useAction();
  // The Designer whose UI grill started here: its link stays once the server stops naming a Designer.
  const [sent, setSent] = useState<Wait["designer"]>(null);
  const [asked, setAsked] = useState(false);
  return { grill, ask, skip, sent, setSent, asked, setAsked, error: grill.error ?? ask.error ?? skip.error };
}

type WaitProps = { wait: Wait; spec?: number | null; showButton?: boolean; grill?: ReactNode; onSkip?: () => Promise<unknown> };

/** A design wait's buttons: UI grill, which starts `/grill-ui #<spec>` on the project's Designer until that grill starts
 *  (`grill`: the card's own button in its place), or, when the team has no Designer, asking the setup agent for one
 *  (its link once sent); and Skip design beside it when the card can skip (`onSkip`, which answers once the card shows
 *  the new state). */
export function DesignWaitButtons({ acts, wait, spec, showButton = true, grill: own, onSkip }: WaitProps & { acts: ReturnType<typeof useDesignWait> }) {
  const { grill, ask, skip, sent, setSent, asked, setAsked } = acts;
  const designer = wait.designer;
  const setup = !sent && wait.no_designer ? wait.setup : null;
  return (
    <>
      {own}
      {!own && setup && !asked && (
        <ActionButton
          variant="secondary"
          className="hit-44 text-[12.5px]"
          icon={<Palette className="size-3.5" />}
          pending={ask.busy}
          pendingLabel="Sending…"
          disabled={skip.busy}
          title={setup.message}
          onClick={() => {
            skip.setError(null);
            ask.run(async () => {
              await api.send(setup.agent_id, setup.message);
              setAsked(true);
            });
          }}
          data-ask-designer
        >
          Ask {setup.agent_name} for a Designer
        </ActionButton>
      )}
      {!own && setup && asked && (
        <Link to={`/agents/${setup.agent_id}`} className="text-[12.5px] text-accent hover:underline">
          Sent to {setup.agent_name} · open its chat
        </Link>
      )}
      {!own && showButton && designer && spec && !sent && !setup && (
        <ActionButton
          variant="secondary"
          className="hit-44 text-[12.5px]"
          icon={<Palette className="size-3.5" />}
          pending={grill.busy}
          pendingLabel="Starting…"
          disabled={skip.busy}
          title={`Starts ${designer.agent_name}'s UI grill on #${spec}`}
          onClick={() => {
            skip.setError(null);
            grill.run(async () => {
              const r = await api.uiGrillStart(designer.agent_id, `#${spec}`);
              if (r.busy) throw new Error(`${designer.agent_name} is in another grill: press UI grill again once it ends.`);
              setSent(designer);
            });
          }}
        >
          UI grill
        </ActionButton>
      )}
      {!own && sent && (
        <Link to={`/agents/${sent.agent_id}`} className="text-[12.5px] text-accent hover:underline">
          UI grill started · open {sent.agent_name}'s chat
        </Link>
      )}
      {onSkip && (
        <ActionButton
          variant="ghost"
          className={cx("hit-44 text-[12.5px]", skip.busy && "animate-breathe")}
          icon={<SkipForward className="size-3.5" />}
          pending={skip.busy}
          pendingLabel="Skipping…"
          disabled={grill.busy || ask.busy}
          title={wait.tickets.length > 1 ? "Builds them now, without mockups. The Designer still reviews them." : "Builds it now, without mockups. The Designer still reviews it."}
          onClick={() => {
            grill.setError(null);
            ask.setError(null);
            skip.run(onSkip);
          }}
          data-skip-design
        >
          Skip design
        </ActionButton>
      )}
    </>
  );
}

/** The line under Start delivery (or a started Delivery) while its tickets wait for the design: who waits, then its
 *  buttons ([`DesignWaitButtons`]). Without `text` only the buttons show: the Delivery's state line already says who
 *  waits, when the wait is all that holds it. A refusal goes under the line. On a phone the buttons go under the text. */
export function DesignWait({ wait, spec, started, standalone = false, className, showButton = true, grill, onSkip, text = true }: WaitProps & { started: boolean; standalone?: boolean; className?: string; text?: boolean }) {
  const acts = useDesignWait();
  return (
    <div className={cx("flex flex-wrap items-center gap-x-3 gap-y-2", className)} data-design-wait={text ? "" : "buttons"}>
      {text && <span className="min-w-0 flex-1 basis-60 text-[12.5px] text-fg-2 max-md:basis-full">{designWaitText(wait.tickets, started, standalone, !!wait.no_designer)}</span>}
      {/* One group, so a long label ("Ask lofty for a Designer") takes Skip design under the text with it. */}
      <span className="flex flex-wrap items-center gap-x-3 gap-y-2">
        <DesignWaitButtons acts={acts} wait={wait} spec={spec} showButton={showButton} grill={grill} onSkip={onSkip} />
      </span>
      <ErrorLine error={acts.error} className="basis-full" />
    </div>
  );
}
