import { lazy, Suspense, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";
import { Link, useLocation, useNavigate } from "react-router";
import { BarChart3 } from "lucide-react";
import { api } from "../lib/api";
import { useServerEvents, type ServerEvent } from "../lib/events";
import { cx } from "../lib/format";
import { useAgents } from "../hooks/lists";
import { pickGreeting } from "../lib/greetings";
import { flockCast, flockTip, onStalled, ticketOf } from "../lib/flock";
import type { DeliverySummary } from "../lib/specViews";
import type { FlockAgent } from "../components/AgentFlock";
import { ForYou } from "./home/ForYou";

// three.js loads only with the Home.
const AgentFlock = lazy(() => import("../components/AgentFlock"));

/** Under 700px the title is centred and the flock sits in two bands, above and below it. */
const PHONE = "(max-width: 699.98px)";
function usePhone() {
  return useSyncExternalStore(
    (cb) => {
      const m = window.matchMedia(PHONE);
      m.addEventListener("change", cb);
      return () => m.removeEventListener("change", cb);
    },
    () => window.matchMedia(PHONE).matches,
  );
}

/** "Thursday, Dec 3 · 6 agents working". */
function eyebrowText(now: Date, working: number) {
  const day = now.toLocaleDateString("en-US", { weekday: "long", month: "short", day: "numeric" });
  return `${day} · ${working} agent${working === 1 ? "" : "s"} working`;
}

/** The Deliveries, for the flock's tooltips and Stalled dots: loaded once, then again (debounced) on a Delivery event. */
function useDeliveries() {
  const [all, setAll] = useState<DeliverySummary[]>([]);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const load = useCallback(() => {
    api.deliverySummaries().then(setAll).catch(() => {});
  }, []);
  useEffect(() => {
    load();
    return () => {
      if (timer.current) clearTimeout(timer.current);
    };
  }, [load]);
  useServerEvents(
    useCallback(
      (e: ServerEvent) => {
        if (e.type !== "delivery" && e.type !== "resync") return;
        if (timer.current) clearTimeout(timer.current);
        timer.current = setTimeout(load, 800);
      },
      [load],
    ),
  );
  return all;
}

/** Home: the greeting, the Overview / Stats switch and the agent flock over the Home's backdrop, then the tab. Overview
 *  (`/`) starts with For you; Stats lives at `/stats`. */
export default function HomePage() {
  const { pathname } = useLocation();
  const stats = pathname === "/stats";
  const navigate = useNavigate();
  const phone = usePhone();
  const agents = useAgents().items;
  const deliveries = useDeliveries();
  const [greeting] = useState(pickGreeting);
  const [scroller, setScroller] = useState<HTMLDivElement | null>(null);

  const working = (agents ?? []).filter((a) => a.running).length;
  const flock = useMemo<FlockAgent[]>(() => {
    const all = (agents ?? []).map((a) => {
      const busy = !!a.running;
      return {
        id: a.id,
        svg: a.avatar.svg,
        lead: a.role === "lead",
        working: busy,
        dot: busy ? (onStalled(a.id, deliveries) ? "bad" : "accent") : null,
        tip: flockTip(a.name, busy, ticketOf(a.id, deliveries)),
      } satisfies FlockAgent;
    });
    // Working agents first: they take the larger, nearer spots.
    return flockCast([...all.filter((a) => a.working), ...all.filter((a) => !a.working)], phone);
  }, [agents, deliveries, phone]);

  return (
    <div ref={setScroller} className="h-full overflow-y-auto">
      <div className="motion-calm relative">
        {/* The Home's backdrop: a hairline grid fading downward, a lime glow with a touch of info at the top right. */}
        <div aria-hidden className="pointer-events-none absolute inset-x-0 top-0 h-[900px] overflow-hidden">
          <div className="hairline-grid absolute inset-0 [mask-image:linear-gradient(to_bottom,black,transparent)]" />
          <div className="absolute -top-40 right-[-10%] h-[420px] w-[620px] rounded-full bg-[radial-gradient(closest-side,rgb(200_242_109/0.13),transparent)] blur-2xl" />
          <div className="absolute -top-20 right-[25%] h-[300px] w-[400px] rounded-full bg-[radial-gradient(closest-side,rgb(140_184_255/0.07),transparent)] blur-2xl" />
        </div>

        <section className="relative mx-auto max-w-[1600px] px-5 max-md:px-4">
          <div className={cx("absolute", phone ? "inset-0" : "inset-y-0 right-0 w-1/2")}>
            <Suspense fallback={null}>
              <AgentFlock agents={flock} phone={phone} scroller={scroller} onOpen={(id) => navigate(`/agents/${encodeURIComponent(id)}`)} />
            </Suspense>
          </div>
          <div className={cx("relative z-10 animate-rise", phone ? "flex flex-col items-center pb-36 pt-40 text-center" : "max-w-[50%] pb-14 pt-24")}>
            <div className="eyebrow mb-4">{eyebrowText(new Date(), working)}</div>
            <h1 className="text-balance font-serif text-[52px] leading-[1.02] tracking-[-0.02em] text-fg max-[700px]:text-[36px]">
              {/* each half stays whole, so lines only break between them */}
              <span className="inline-block">{greeting[0]}</span> <em className="inline-block text-accent">{greeting[1]}</em>
            </h1>
            <Segmented
              className="mt-8"
              active={stats ? 1 : 0}
              tabs={[
                { to: "/", label: "Overview" },
                { to: "/stats", label: "Stats" },
              ]}
            />
          </div>
        </section>

        <div className="relative mx-auto max-w-[1600px] px-5 pb-12 max-md:px-4">
          {stats ? (
            <StatsSoon />
          ) : (
            <div className="grid items-start gap-6 lg:grid-cols-2">
              <div className="min-w-0 space-y-6">
                <ForYou />
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}

/** A `segmented` switch of links: the active pill slides between them. */
function Segmented({ tabs, active, className }: { tabs: { to: string; label: string }[]; active: number; className?: string }) {
  const nav = useRef<HTMLElement>(null);
  const [pill, setPill] = useState<{ left: number; width: number } | null>(null);
  useLayoutEffect(() => {
    const a = nav.current?.children[active + 1] as HTMLElement | undefined;
    if (a) setPill({ left: a.offsetLeft, width: a.offsetWidth });
  }, [active]);
  return (
    <nav ref={nav} aria-label="Home" className={cx("relative inline-flex items-center rounded-full border border-line bg-ink-900 p-0.5", className)}>
      <span aria-hidden className={cx("absolute inset-y-0.5 rounded-full bg-white/10 transition-[left,width] duration-300 ease-out", !pill && "hidden")} style={pill ?? undefined} />
      {tabs.map((t, i) => (
        <Link
          key={t.to}
          to={t.to}
          aria-current={i === active ? "page" : undefined}
          className={cx("relative rounded-full px-4 py-1.5 text-[13.5px] transition-colors", i === active ? "text-fg" : "text-fg-3 hover:text-fg")}
        >
          {t.label}
        </Link>
      ))}
    </nav>
  );
}

/** Stats, until its numbers and charts come. */
function StatsSoon() {
  return (
    <section className="panel animate-rise flex flex-col items-center gap-1.5 px-5 py-14 text-center" aria-label="Stats">
      <BarChart3 className="mb-2 size-6 text-fg-3" aria-hidden />
      <p className="text-[13.5px] text-fg-2">Stats are on their way.</p>
      <p className="text-[12.5px] text-fg-3">This week's numbers, with commits, velocity, runs and cost per project and agent, show up here.</p>
    </section>
  );
}
