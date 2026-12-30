import { useState, type ReactNode } from "react";
import { Link } from "react-router";
import { api } from "../lib/api";
import { cx } from "../lib/format";
import { useAction } from "../lib/useAction";
import { ActionButton } from "./ActionButton";
import { ErrorLine } from "./Callout";

/** Who to ask and what to send, as the server words it. */
export type LeadAsk = { agent_id: string; agent_name: string; message: string };

/** The offer to send the project's Lead the server's message (`ask.message`, its title): `label` on the button,
 *  breathing while it sends, then the link to the Lead's chat in its place. `data` marks the button for tests; `note`
 *  goes beside it; `buttonClassName` adds to the button's classes. The user merges whatever the Lead opens: Loft itself changes nothing. */
export function AskLead({ ask, label, icon, note, data, className, buttonClassName }: { ask: LeadAsk; label: ReactNode; icon?: ReactNode; note?: ReactNode; data: string; className?: string; buttonClassName?: string }) {
  const send = useAction();
  const [sent, setSent] = useState(false);
  return (
    <div className={cx("flex flex-wrap items-center gap-x-3 gap-y-1.5", className)}>
      {sent ? (
        <Link to={`/agents/${ask.agent_id}`} className="text-[12.5px] text-accent hover:underline">
          Sent to {ask.agent_name} · open its chat
        </Link>
      ) : (
        <ActionButton
          variant="secondary"
          className={cx("hit-44 text-[12.5px]", send.busy && "animate-breathe", buttonClassName)}
          icon={icon}
          pending={send.busy}
          pendingLabel="Sending…"
          title={ask.message}
          onClick={() =>
            send.run(async () => {
              await api.send(ask.agent_id, ask.message);
              setSent(true);
            })
          }
          {...{ [`data-${data}`]: true }}
        >
          {label}
        </ActionButton>
      )}
      {note && <span className="text-[12.5px] text-fg-3">{note}</span>}
      <ErrorLine error={send.error} className="basis-full" />
    </div>
  );
}
