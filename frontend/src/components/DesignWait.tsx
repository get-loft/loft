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

/** What a card says of tickets waiting for the design: only who waits, the buttons beside it say what comes next. */
export function designWaitText(tickets: string[], started: boolean, standalone = false): string {
  return `${designWaiting(tickets, started, standalone)}.`;
}

/** The line under Start delivery (or a started Delivery) while its tickets wait for the design, with a UI grill button
 *  that starts `/grill-ui #<spec>` on the project's Designer until that grill starts (`grill`: the card's own button in its
 *  place), and Skip design beside it when the card can skip (`onSkip`, which answers once the card shows the new state).
 *  A refusal goes under the line. On a phone the buttons go under the text. */
export function DesignWait({ wait, spec, started, standalone = false, className, showButton = true, grill: own, onSkip }: { wait: Wait; spec?: number | null; started: boolean; standalone?: boolean; className?: string; showButton?: boolean; grill?: ReactNode; onSkip?: () => Promise<unknown> }) {
  const grill = useAction();
  const skip = useAction();
  const [sent, setSent] = useState(false);
  const designer = wait.designer;
  return (
    <div className={cx("flex flex-wrap items-center gap-x-3 gap-y-2", className)} data-design-wait>
      <span className="min-w-0 flex-1 basis-60 text-[12.5px] text-fg-2 max-md:basis-full">{designWaitText(wait.tickets, started, standalone)}</span>
      {own}
      {!own && showButton && designer && spec && !sent && (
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
              setSent(true);
            });
          }}
        >
          UI grill
        </ActionButton>
      )}
      {!own && sent && designer && (
        <Link to={`/agents/${designer.agent_id}`} className="text-[12.5px] text-accent hover:underline">
          UI grill started · open {designer.agent_name}'s chat
        </Link>
      )}
      {onSkip && (
        <ActionButton
          variant="ghost"
          className={cx("hit-44 text-[12.5px]", skip.busy && "animate-breathe")}
          icon={<SkipForward className="size-3.5" />}
          pending={skip.busy}
          pendingLabel="Skipping…"
          disabled={grill.busy}
          title={wait.tickets.length > 1 ? "Builds them now, without mockups. The Designer still reviews them." : "Builds it now, without mockups. The Designer still reviews it."}
          onClick={() => {
            grill.setError(null);
            skip.run(onSkip);
          }}
          data-skip-design
        >
          Skip design
        </ActionButton>
      )}
      <ErrorLine error={grill.error ?? skip.error} className="basis-full" />
    </div>
  );
}
