// Settings → Components: every Component in the registry, with a live example drawn by the chat's own code, and the
// cards only Loft places. A gallery to read: nothing to save.
import { useCallback, useEffect, useState } from "react";
import { Blocks, CircleHelp, ClipboardList, Flag, ListChecks, ShieldCheck, TriangleAlert, type LucideIcon } from "lucide-react";
import { api, type RegistryComponent } from "../lib/api";
import { SettingsCard } from "../components/SettingsCard";
import { Callout } from "../components/Callout";
import { MessageComponents, draws } from "./agents/Components";

/** Loft's own cards' icons; one Loft adds later gets the Components icon until it has its own. */
const LOFTS_ICONS: Record<string, LucideIcon> = { permission: ShieldCheck, question: CircleHelp, plan: ClipboardList, grill_round: ListChecks, end_of_planning: Flag };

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
          {draws({ name: c.name, data: c.example, text: "" }) && (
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
