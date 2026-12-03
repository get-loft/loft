/** The Home's agent flock, without three.js: who floats where, how big, and what its tooltip says. */
import type { DeliverySummary } from "./specViews.ts";

/** A sticker's place in the flock's box: `x` and `y` from 0 to 1 (y down), `depth` from 0 (far) to 1 (near), and its
 *  size as a share of the box's height. */
export type Spot = { x: number; y: number; depth: number; size: number };

/** A fixed pseudo-random number in [0, 1) for a seed, so the flock keeps its shape from one visit to the next. */
function jitter(seed: number): number {
  const s = Math.sin(seed * 127.1 + 311.7) * 43758.5453;
  return s - Math.floor(s);
}

/** How many stickers the flock shows: two bands of 6 on a phone, about the mockup's handful on a wide screen. */
export const FLOCK_MAX = { phone: 12, wide: 12 };

/** Who floats in the flock: every working agent, then idle ones while there's room (FLOCK_MAX), the rest left out.
 *  Keeps the order of `agents`. */
export function flockCast<T extends { working: boolean }>(agents: T[], phone: boolean): T[] {
  const room = Math.max(0, (phone ? FLOCK_MAX.phone : FLOCK_MAX.wide) - agents.filter((a) => a.working).length);
  let idle = 0;
  return agents.filter((a) => a.working || idle++ < room);
}

/** Where each sticker floats, working agents first in `working`. On a wide screen they fill the right half on a
 *  jittered grid; on a phone they sit in two bands, above and below the title (the top and bottom fifth of the box),
 *  taking turns so the working ones split between them. */
export function flockSpots(working: boolean[], phone: boolean): Spot[] {
  const n = working.length;
  if (n === 0) return [];
  const size = (w: boolean) => (phone ? (w ? 0.13 : 0.085) : w ? 0.2 : 0.12);
  if (phone) {
    const top = Math.ceil(n / 2);
    return working.map((w, i) => {
      const band = i % 2;
      const k = Math.floor(i / 2);
      const count = band ? n - top : top;
      // A margin on each side, so an edge sticker isn't cut off.
      const x = 0.08 + ((k + 0.5 + (jitter(i) - 0.5) * 0.5) / count) * 0.84;
      const y = (band ? 0.86 : 0.1) + (jitter(i + 50) - 0.5) * 0.06;
      return { x, y, depth: w ? 0.6 + jitter(i + 99) * 0.4 : jitter(i + 99) * 0.4, size: size(w) };
    });
  }
  const cols = Math.max(2, Math.ceil(Math.sqrt(n * 1.4)));
  const rows = Math.ceil(n / cols);
  return working.map((w, i) => {
    const c = i % cols;
    const r = Math.floor(i / cols);
    const x = 0.08 + ((c + 0.5 + (jitter(i) - 0.5) * 0.6) / cols) * 0.84;
    const y = 0.12 + ((r + 0.5 + (jitter(i + 50) - 0.5) * 0.6) / rows) * 0.76;
    return { x, y, depth: w ? 0.55 + jitter(i + 99) * 0.45 : jitter(i + 99) * 0.45, size: size(w) };
  });
}

/** What the flock needs of each Delivery: whether it's Stalled, and which agent is on which ticket. */
type Work = Pick<DeliverySummary, "state" | "agent_id" | "tickets">;

/** Deliveries no agent works on any more, or not yet. */
const QUIET = ["planned", "ready", "settled", "merged"];

/** The ticket an agent works on in a running Delivery, as "#604 Filter chips", or null. */
export function ticketOf(agentId: string, deliveries: Work[]): string | null {
  for (const d of deliveries) {
    if (QUIET.includes(d.state)) continue;
    const t = d.tickets.find((t) => t.agent_id === agentId && t.state !== "done" && t.state !== "closed");
    if (t) return `#${t.number} ${t.title}`;
  }
  return null;
}

/** Whether the agent is on a Stalled Delivery: its step or one of its tickets. */
export function onStalled(agentId: string, deliveries: Work[]): boolean {
  return deliveries.some((d) => d.state === "stalled" && (d.agent_id === agentId || d.tickets.some((t) => t.agent_id === agentId)));
}

/** A sticker's tooltip: "Dev · on #604 Filter chips", "Dev · working" or "Dev · idle". */
export function flockTip(name: string, working: boolean, ticket: string | null): string {
  return `${name} · ${ticket ? `on ${ticket}` : working ? "working" : "idle"}`;
}
