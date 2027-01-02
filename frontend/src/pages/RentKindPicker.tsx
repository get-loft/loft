// Finds a kind of computer to rent among the hundreds offered (#1421): a search, two filters, and the kinds that match.
import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { Search } from "lucide-react";
import { cx } from "../lib/format";
import { CARDS, dollars, findKinds, kindText, type Card, type RentKind } from "../lib/heavyJobs";
import { Dialog } from "../components/Dialog";
import { ElasticPill } from "../components/ElasticPill";

const FOCUS = "focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-accent";

/** `kinds`: those that can be added, the cheapest first. `most`: the highest price per hour, which left out the others, or none yet. */
export function RentKindPicker({ kinds, most, onPick, onClose }: { kinds: RentKind[]; most: number | null; onPick: (kind: string) => void; onClose: () => void }) {
  const [q, setQ] = useState("");
  const [card, setCard] = useState<Card>("all");
  const [cpus, setCpus] = useState("");
  const [at, setAt] = useState(0);
  const list = useRef<HTMLDivElement>(null);
  const found = useMemo(() => findKinds(kinds, q, card, Number(cpus)), [kinds, q, card, cpus]);
  useEffect(() => {
    setAt(0);
    if (list.current) list.current.scrollTop = 0;
  }, [q, card, cpus]);
  const onKey = (e: KeyboardEvent) => {
    if (e.nativeEvent.isComposing || !found.length) return;
    if (e.key === "Enter") {
      e.preventDefault();
      onPick(found[at].kind);
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const to = (at + (e.key === "ArrowDown" ? 1 : found.length - 1)) % found.length;
      setAt(to);
      // Only the keys scroll: a row under the mouse would move away from it.
      list.current?.children[to].scrollIntoView?.({ block: "nearest" });
    }
  };
  return (
    <Dialog title="Add a kind of computer" size="lg" top onClose={onClose} className="flex flex-col">
      <label className="flex shrink-0 items-center gap-2 border-b border-line px-4 py-3">
        <Search className="size-4 shrink-0 text-fg-3" />
        <input
          autoFocus
          value={q}
          onChange={(e) => setQ(e.target.value)}
          onKeyDown={onKey}
          role="combobox"
          aria-label="Search kinds of computer"
          aria-expanded={found.length > 0}
          aria-controls="rent-kinds"
          aria-autocomplete="list"
          aria-activedescendant={found.length ? `rent-kind-${at}` : undefined}
          placeholder="Name, card, CPUs or memory"
          className="w-full min-w-0 bg-transparent text-[13.5px] outline-none placeholder:text-fg-3"
        />
      </label>
      <div className="flex shrink-0 flex-wrap items-center gap-x-5 gap-y-2 border-b border-line px-4 py-2.5 text-[12.5px] text-fg-2">
        <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
          <span id="rent-card">Graphics card</span>
          <div role="group" aria-labelledby="rent-card" className="relative inline-flex items-center rounded-full border border-line bg-ink-850 p-0.5">
            <ElasticPill className="inset-y-0.5 bg-white/10" />
            {CARDS.map(([c, name]) => (
              <button key={c} type="button" data-tab aria-pressed={c === card} onClick={() => setCard(c)} className={cx("relative rounded-full px-3 py-1 transition-colors max-sm:h-11", FOCUS, c === card ? "text-fg" : "text-fg-3 hover:text-fg")}>
                {name}
              </button>
            ))}
          </div>
        </div>
        <label className="flex items-center gap-2">
          At least
          <input className="input w-20 py-1 font-mono text-[12.5px] tabular-nums max-sm:h-11" type="number" min={1} step={1} value={cpus} onChange={(e) => setCpus(e.target.value)} />
          CPUs
        </label>
      </div>
      <p role="status" className="shrink-0 px-4 pb-1.5 pt-2.5 text-[12px] text-fg-3">
        {found.length ? `${found.length} ${found.length === 1 ? "kind" : "kinds"}, the cheapest first` : `No kind matches.${most ? ` Your highest price per hour, ${dollars(most)}, may hide some.` : ""}`}
      </p>
      <div ref={list} id="rent-kinds" role="listbox" aria-label="Kinds of computer" className="min-h-0 flex-1 overflow-y-auto pb-1.5">
        {found.map((k, i) => (
          <div key={k.kind} id={`rent-kind-${i}`} role="option" aria-selected={i === at} onMouseMove={() => setAt(i)} onClick={() => onPick(k.kind)} className={cx("flex cursor-pointer gap-3 px-4 py-2", i === at && "bg-ink-800")}>
            <span className="w-14 shrink-0 font-mono text-[12px] leading-5 text-fg-2 tabular-nums">{dollars(k.price)}</span>
            <span className="min-w-0 flex-1 [overflow-wrap:anywhere]">
              <span className="block text-[13px]">{kindText(k)}</span>
              <span className="block font-mono text-[11.5px] text-fg-3">{k.kind}</span>
            </span>
          </div>
        ))}
      </div>
      <p className="flex shrink-0 gap-3 border-t border-line px-4 py-2.5 text-[11px] text-fg-3 max-sm:hidden">
        <span><kbd className="font-mono">↑↓</kbd> move</span>
        <span><kbd className="font-mono">↵</kbd> add</span>
        <span><kbd className="font-mono">esc</kbd> close</span>
      </p>
    </Dialog>
  );
}
