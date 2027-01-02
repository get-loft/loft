import { useCallback, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { ArrowDown, ArrowUp, Plus, X } from "lucide-react";
import { api } from "../lib/api";
import { cx } from "../lib/format";
import { dollars, kindText, rentedState, rentRefused, type HeavyJob, type Rent, type RentKind, type RentSettings } from "../lib/heavyJobs";
import { fmtSpan } from "../lib/time";
import { errorText, useAction } from "../lib/useAction";
import { useNow } from "../lib/useNow";
import { Callout, ErrorLine } from "../components/Callout";
import { Dialog } from "../components/Dialog";
import { SettingsCard } from "../components/SettingsCard";
import { StateChip } from "../components/StateChip";
import { Switch } from "../components/Toggle";
import { RentKindPicker } from "./RentKindPicker";

const FOCUS = "focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-accent";

/** Rented computers: on or off, what Loft rents now, what it costs and which of the `running` jobs it has, and what was spent this
 *  month. */
export function RentedComputers({ rent, running, onChanged }: { rent: Rent; running: HeavyJob[]; onChanged: () => void }) {
  const [editing, setEditing] = useState<"edit" | "on" | null>(null);
  const save = useAction();
  const { settings: s, computers } = rent;
  const atOnce = s.computers ?? 1;
  const chosen = s.kinds.length > 0 && s.price > 0 && s.month > 0;
  const now = useNow(1000, computers.length > 0);
  // What was spent grows with no news from the server.
  useEffect(() => {
    if (!computers.length) return;
    const t = setInterval(onChanged, 60_000);
    return () => clearInterval(t);
  }, [computers.length, onChanged]);
  const turn = (on: boolean) =>
    on && !chosen
      ? setEditing("on")
      : void save.run(async () => {
          await api.saveRent({ ...s, on });
          onChanged();
        });
  return (
    <SettingsCard
      id="heavy-rent"
      title="Rented computers"
      description="When enough jobs that may run on any computer wait, Loft rents one with NVIDIA Brev, runs them there and deletes it."
      action={<Switch on={s.on} disabled={save.busy} onChange={turn} aria-label="Rent computers" className="hit-44 mt-0.5" />}
      error={save.error}
    >
      {computers.length > 0 && (
        <ul>
          {computers.map((r) => {
            const hours = Math.max(0, now - Date.parse(r.created_at)) / 3_600_000;
            return (
              <li key={r.name} className="border-t border-line py-2.5 first:border-0 first:pt-0 last:pb-0">
                <div className="flex flex-wrap items-center gap-2 text-[13.5px] font-medium">
                  <span className="min-w-0 [overflow-wrap:anywhere]">{r.name}</span>
                  <StateChip {...rentedState(r)} />
                </div>
                <div className="font-mono text-[12px] text-fg-3 tabular-nums [overflow-wrap:anywhere]">{`${r.kind} · ${dollars(r.price)} an hour · ${fmtSpan(hours * 3600)} · ${dollars(hours * r.price)}`}</div>
                {running.filter((j) => j.helper === r.name).map((j) => (
                  <div key={j.id} className="truncate font-mono text-[12px] text-fg-2" title={j.command}>{j.agent_name} · {j.command}</div>
                ))}
                {r.stuck && <p className="text-[12.5px] text-bad [overflow-wrap:anywhere]">It may still cost money. Loft goes on trying, or delete it in Brev. {r.stuck}</p>}
              </li>
            );
          })}
        </ul>
      )}
      {rent.failed && <p className="text-[12.5px] text-warn [overflow-wrap:anywhere]">Loft couldn't rent a computer the last time: {rent.failed}.</p>}
      <div className="flex items-center gap-3 max-sm:flex-wrap">
        <div className="min-w-0 flex-1 text-[12.5px] text-fg-2">
          <p>
            Spent this month: <span className="font-mono tabular-nums">{dollars(rent.spent)}{s.month > 0 && ` of ${dollars(s.month)}`}</span>
          </p>
          <p className="text-fg-3">
            {chosen ? `Up to ${atOnce > 1 ? `${atOnce} at a time, ${dollars(s.price)} an hour each and ${dollars(atOnce * s.price)} together` : `${dollars(s.price)} an hour`}, when ${s.jobs === 1 ? "1 job waits" : `${s.jobs} jobs wait`} or one has for ${s.minutes} min.` : "Choose which computers Loft may rent, and what they may cost."}
          </p>
        </div>
        <button type="button" className={cx("btn shrink-0 max-sm:h-11 max-sm:w-full max-sm:justify-center", FOCUS)} aria-label={chosen ? "Change what Loft may rent" : "Set up rented computers"} onClick={() => setEditing("edit")}>{chosen ? "Change" : "Set up"}</button>
      </div>
      {editing && <RentDialog settings={s} on={s.on || editing === "on"} onSaved={onChanged} onClose={() => setEditing(null)} />}
    </SettingsCard>
  );
}

const FIELDS = [
  { key: "price", label: "Highest price per hour", unit: "$", hint: "For each computer. One that costs more isn't rented." },
  { key: "month", label: "Monthly limit", unit: "$", hint: "For all of them together. Loft deletes them when it is reached." },
  { key: "computers", label: "Computers at the same time", unit: "", hint: "From 1 to 5." },
  { key: "jobs", label: "Jobs to wait for", unit: "", hint: "Loft rents one when this many wait." },
  { key: "minutes", label: "Longest wait", unit: "min", hint: "Then it rents one for fewer jobs too." },
] as const;

/** What Loft may rent: the kinds in order of preference, and the limits. `on`: saving turns renting on, or leaves it on. */
function RentDialog({ settings, on, onSaved, onClose }: { settings: RentSettings; on: boolean; onSaved: () => void; onClose: () => void }) {
  const [kinds, setKinds] = useState(settings.kinds);
  const [draft, setDraft] = useState(() => Object.fromEntries(FIELDS.map(({ key }) => [key, settings[key] ? String(settings[key]) : key === "computers" ? "1" : ""])) as Record<(typeof FIELDS)[number]["key"], string>);
  const [offered, setOffered] = useState<{ kinds: RentKind[]; partial?: boolean; problem: string | null } | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const load = useCallback(() => {
    setFailed(null);
    api.rentKinds().then(setOffered, (e) => setFailed(errorText(e)));
  }, []);
  useEffect(load, [load]);
  const [adding, setAdding] = useState(false);
  const save = useAction();
  const most = Number(draft.price) || null;
  const together = most && !rentRefused(draft.computers, "1", "1") ? ` Together they cost up to ${dollars(most * Number(draft.computers))} an hour.` : "";
  // After a move or a removal the button pressed may be off or gone: the focus goes on in the row the user is at, or to
  // the button that adds one once none is left.
  const area = useRef<HTMLDivElement>(null);
  const goesTo = useRef<{ row: number; button: number } | null>(null);
  useEffect(() => {
    const to = goesTo.current;
    goesTo.current = null;
    if (!to) return;
    const buttons = area.current?.querySelectorAll("li")[to.row]?.querySelectorAll("button");
    // Up is off in the first row, Down in the last: then the other of the two.
    (buttons ? (buttons[to.button].disabled ? buttons[1 - to.button] : buttons[to.button]) : area.current?.querySelector("button"))?.focus();
  }, [kinds]);
  const move = (i: number, by: number) => {
    goesTo.current = { row: i + by, button: by < 0 ? 0 : 1 };
    setKinds(kinds.map((k, n) => (n === i ? kinds[i + by] : n === i + by ? kinds[i] : k)));
  };
  const remove = (i: number) => {
    goesTo.current = { row: Math.min(i, kinds.length - 2), button: 2 };
    setKinds(kinds.filter((_, n) => n !== i));
  };
  const submit = () => {
    const refused = rentRefused(draft.computers, draft.jobs, draft.minutes);
    if (refused) return save.setError(refused);
    return save.run(async () => {
      await api.saveRent({ on, kinds, price: Number(draft.price), month: Number(draft.month), computers: Number(draft.computers), jobs: Number(draft.jobs), minutes: Number(draft.minutes) });
      onSaved();
      onClose();
    });
  };
  const icon = cx("btn-ghost hit-44 shrink-0 px-1.5 disabled:opacity-40", FOCUS);
  return (
    <Dialog title="Rented computers" onClose={onClose} size="lg" className="space-y-4 p-5">
      <h3 className="text-[16px] font-medium tracking-[-0.01em]">Rented computers</h3>
      <p className="text-[13px] text-fg-2">
        They get the folders their jobs name, and none of your keys or logins. Loft deletes one after 5 minutes with no job, and after 8 hours at most.
      </p>
      {offered?.problem && <Callout tone="warn">{offered.problem}.</Callout>}
      <div ref={area} className="space-y-2">
        <h4 className="eyebrow">Kinds of computer</h4>
        {kinds.length > 0 && (
          <ol>
            {kinds.map((kind, i) => {
              const k = offered?.kinds.find((k) => k.kind === kind);
              const last = i === kinds.length - 1;
              return (
                <li key={kind} className="flex items-center gap-2 border-t border-line py-2 first:border-0">
                  <span className="w-5 shrink-0 text-center font-mono text-[11px] text-fg-3 tabular-nums">{i + 1}</span>
                  <div className="min-w-0 flex-1">
                    <div className="text-[13px] [overflow-wrap:anywhere]">{k ? kindText(k) : kind}</div>
                    <div className="font-mono text-[11.5px] text-fg-3 tabular-nums [overflow-wrap:anywhere]">{k ? `${kind} · ${dollars(k.price)} an hour · ${k.at_once} ${k.at_once === 1 ? "job" : "jobs"} at once` : offered && !offered.partial && "Not offered now"}</div>
                    {k && most && k.price > most && <div className="text-[12px] text-warn">Over your highest price</div>}
                  </div>
                  <button type="button" className={icon} aria-label={`Move ${kind} up`} disabled={i === 0} onClick={() => move(i, -1)}><ArrowUp className="size-3.5" /></button>
                  <button type="button" className={icon} aria-label={`Move ${kind} down`} disabled={last} onClick={() => move(i, 1)}><ArrowDown className="size-3.5" /></button>
                  <button type="button" className={icon} aria-label={`Remove ${kind}`} onClick={() => remove(i)}><X className="size-3.5" /></button>
                </li>
              );
            })}
          </ol>
        )}
        {failed ? (
          <ErrorLine error={`Couldn't read what can be rented: ${failed}`} onRetry={load} />
        ) : offered ? (
          <button type="button" className={cx("btn max-sm:h-11 max-sm:w-full max-sm:justify-center", FOCUS)} aria-haspopup="dialog" onClick={() => setAdding(true)}><Plus className="size-3.5" /> Add a kind…</button>
        ) : (
          <div className="skeleton h-10 rounded-lg" aria-busy="true" aria-label="Loading what can be rented" />
        )}
        {adding && offered && createPortal(
          <RentKindPicker
            kinds={offered.kinds.filter((k) => (!most || k.price <= most) && !kinds.includes(k.kind))}
            most={most}
            onClose={() => setAdding(false)}
            onPick={(kind) => {
              setKinds([...kinds, kind]);
              setAdding(false);
            }}
          />,
          document.body,
        )}
        <p className="text-[12px] text-fg-3">Loft rents the first one. When it isn't offered or doesn't start, it tries the next.</p>
      </div>
      <div className="grid gap-4 sm:grid-cols-2">
        {FIELDS.map(({ key, label, unit, hint }) => (
          <label key={key} className="block space-y-1">
            <span className="text-[13px]">{label}</span>
            <span className="flex items-center gap-2 text-[12.5px] text-fg-3">
              {unit === "$" && unit}
              <input
                className="input w-24 py-1.5 font-mono text-[12.5px] tabular-nums max-sm:h-11"
                type="number"
                min={unit === "$" ? 0 : 1}
                step={unit === "$" ? "any" : 1}
                value={draft[key]}
                onChange={(e) => {
                  save.setError(null);
                  setDraft({ ...draft, [key]: e.target.value });
                }}
              />
              {unit !== "$" && unit}
            </span>
            <span className="block text-[12px] text-fg-3">{hint}{key === "computers" && together}</span>
          </label>
        ))}
      </div>
      <ErrorLine error={save.error} />
      <div className="flex justify-end gap-2 pt-1.5">
        <button type="button" className={cx("btn-ghost max-sm:h-11", FOCUS)} onClick={onClose}>Cancel</button>
        <button type="button" className={cx("btn-primary max-sm:h-11", FOCUS, save.busy && "animate-breathe")} aria-busy={save.busy} onClick={() => void submit()}>{on && !settings.on ? "Turn on" : "Save"}</button>
      </div>
    </Dialog>
  );
}
