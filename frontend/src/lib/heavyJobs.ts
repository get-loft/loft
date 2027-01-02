import { parseSlots } from "./loftCi.ts";
import { fmtSpan, relTime } from "./time.ts";

/** A heavy job, as `GET /api/heavy-jobs` lists it. */
export type HeavyJob = {
  id: string;
  agent_id: string;
  agent_name: string;
  command: string;
  /** The Mac it runs on, or ran on. */
  mac: string;
  /** The one computer it may run on, by name, if its agent or the user chose one. */
  only: string | null;
  /** It may run on any computer, a Linux one too. */
  any?: boolean;
  /** It needs a graphics card that can draw. */
  gpu?: boolean;
  /** The Helper Mac it runs on, or ran on: null for this Mac. */
  helper: string | null;
  /** `finished`: its command ended, with `exit_code`. */
  state: "waiting" | "running" | "finished" | "cancelled" | "interrupted";
  asked_at: string;
  /** Null for one that never ran. */
  started_at: string | null;
  /** On a helper computer, when its command started: until then that computer gets ready. Missing on a job saved before Loft kept it. */
  ran_at?: string | null;
  ended_at: string | null;
  exit_code: number | null;
  /** While it waits: why Loft couldn't rent a computer for it. Once it ended: why. */
  why?: string | null;
  /** While it waits: where it may run, the `to` of one of `moves`, which is where the user can move it. */
  to?: string;
  moves?: Move[];
};

/** A place the user can move a job that waits to. `to`: `here` for this Mac, a helper's id, `any_mac`, or `any` for any computer.
 *  `room`: that one computer has room for it now. `asked`: its agent chose this. `no`: why it can't go there. */
export type Move = { to: string; name: string; room: boolean; asked: boolean; no: string | null };

/** Where a job that waits may run, in a few words. */
export const mayRunOn = (j: HeavyJob) => (j.only ? `Only ${j.only}` : j.any ? "Any computer" : j.to === "here" ? `Only ${j.mac}` : "Any Mac");

/** What else to know of a job that waits: that it needs a graphics card, and why Loft rented none for it. */
export const waitNotes = (j: HeavyJob) => (j.state === "waiting" ? [j.gpu ? "Needs a graphics card" : "", j.why ?? ""].filter(Boolean) : []);

/** "Any Mac" for "any Mac"; a computer's own name stays as it is. */
export const sentence = (name: string) => name.replace(/^any /, "Any ");

/** What a place to move to is and whether it has room, or why the job can't go there. */
export function moveNote(m: Move, jobs: HeavyJobsView): string {
  if (m.to === "any_mac" || m.to === "any") return m.no ?? "The first with room";
  const helper = jobs.helpers.find((h) => h.id === m.to);
  const kind = helper ? systemName(helper.system) : "This Mac";
  if (m.no) return `${kind} · ${m.no}`;
  const state = helper ? helperState(helper).word : "Online";
  return `${kind} · ${state !== "Online" ? `${state}, the job waits for it` : m.room ? "Has room now" : "No room now"}`;
}

/** A computer's kind. */
export type System = "mac" | "linux" | "windows";
export const SYSTEMS: readonly (readonly [System, string])[] = [["mac", "Mac"], ["windows", "Windows"], ["linux", "Linux"]];
export const systemName = (s: System) => SYSTEMS.find(([v]) => v === s)![1];

/** What the user calls a helper of that kind (GLOSSARY.md): only a Mac is a Helper Mac. */
export const helperTerm = (s: System) => (s === "mac" ? "Helper Mac" : "helper computer");

/** Another computer of the user that runs heavy jobs for this Loft. `joining`: allowed, but its helper hasn't called yet. `updating`: it has another version than this Loft,
 *  and gets this one's by itself; `update_error`: why its last try failed. `paused`: it gets no jobs until resumed, whatever its state. `last_seen_at`: null when its helper never called. */
export type HelperMac = { id: string; name: string; system: System; state: "online" | "offline" | "joining" | "updating"; paused: boolean; at_once: number; running: number; update_error: string | null; last_seen_at: string | null };

/** A computer that asked to be a helper in the last minutes. While it waits it has its code, and how many seconds that
 *  can still be allowed; `left`: its terminal stopped waiting. */
export type HelperAsk = { id: string; name: string; system: System; state: "waiting" | "allowed" | "denied" | "expired" | "left"; code: string | null; expires_in: number | null };

/** This Mac's name, how many heavy jobs it runs at once, and the jobs: those waiting in the order they start, those that
 *  ended the latest first. Then the Helper Macs, and the Macs that ask to be one, oldest first; and the line that takes Loft's helper off a Mac. */
export type HeavyJobsView = { mac: string; at_once: number; running: HeavyJob[]; waiting: HeavyJob[]; finished: HeavyJob[]; helpers: HelperMac[]; asks: HelperAsk[]; remove_line: string; rent?: Rent };

/** Whether Loft rents a computer for heavy jobs that wait, and which: the `kinds` allowed, the preferred one first, the highest
 *  `price` per hour of each and the most in a `month` for all, in dollars (0: not chosen yet), how many `computers` at the same time
 *  (missing from older servers, which rent one), and how many `jobs` it waits for, or `minutes`. */
export type RentSettings = { on: boolean; kinds: string[]; price: number; month: number; computers?: number; jobs: number; minutes: number };

/** A computer Loft rents. `stuck`: why it can't be deleted, once that takes too long. */
export type Rented = { name: string; kind: string; price: number; created_at: string; state: "starting" | "running" | "deleting"; stuck: string | null };

/** What was `spent` this month up to now, what Loft rents, and why it couldn't rent any the last time. */
export type Rent = { settings: RentSettings; spent: number; computers: Rented[]; failed: string | null };

/** A kind of computer that can be rented now, its price an hour, and how many jobs it runs `at_once`. */
export type RentKind = { kind: string; gpu: string; gpus: number; vram_gb: number; cpus: number; ram_gb: number; price: number; at_once: number };

export const dollars = (n: number) => `$${n.toFixed(2)}`;

/** "2 × L4 24 GB · 8 CPUs · 32 GB", or "No graphics card · 8 CPUs · 32 GB". */
export function kindText(k: RentKind): string {
  const card = k.gpus > 0 ? `${k.gpus > 1 ? `${k.gpus} × ` : ""}${k.gpu}${k.vram_gb ? ` ${Math.round(k.vram_gb)} GB` : ""}` : "No graphics card";
  return `${card} · ${k.cpus} ${k.cpus === 1 ? "CPU" : "CPUs"} · ${Math.round(k.ram_gb)} GB`;
}

/** Which kinds to look among, by their graphics card. */
export type Card = "all" | "without" | "with";
export const CARDS: readonly (readonly [Card, string])[] = [["all", "All"], ["without", "Without"], ["with", "With"]];

/** The kinds with at least `cpus` CPUs whose name or text has every word typed. A number with its unit counts as one word and is
 *  that number: "16 cpu" finds 16 CPUs, not 116, nor 8 CPUs in a kind named "-16". */
export function findKinds(kinds: RentKind[], typed: string, card: Card, cpus: number): RentKind[] {
  const words = [...typed.toLowerCase().matchAll(/(\d+)\s*(cpu|gb)s?(?!\S)|\S+/g)].map(([word, n, unit]) => (n ? ` ${n} ${unit}` : word));
  return kinds.filter((k) => {
    // The sign for "times" isn't on a keyboard.
    const text = ` ${k.kind} · ${kindText(k)}`.toLowerCase().replace("×", "x");
    return k.cpus >= cpus && (card === "all" || (card === "with") === k.gpus > 0) && words.every((w) => text.includes(w));
  });
}

/** A rented computer's state in a word, with its colours. */
export function rentedState(r: Rented): { word: string; text: string; dot: string } {
  if (r.stuck) return { word: "Can't delete", text: "text-bad", dot: "bg-bad" };
  if (r.state === "running") return { word: "Running", text: "text-good", dot: "bg-good" };
  return { word: r.state === "starting" ? "Starting" : "Deleting", text: "text-fg-2", dot: "bg-fg-3" };
}

/** The line that takes Loft's helper off a Windows PC, in its PowerShell: its Linux, at which the rest goes by itself. */
export const REMOVE_ON_WINDOWS = "wsl --unregister Loft";

/** How long a Helper Mac's code can be allowed (`CODE_LASTS` in helpers.rs). */
export const CODE_SECONDS = 120;

/** A Helper Mac's state in a word, with its colours, and the line under its name. */
export function helperState(m: HelperMac): { word: string; text: string; dot: string; sub: string } {
  if (m.paused)
    return { word: "Paused", text: "text-fg-2", dot: "bg-fg-3", sub: m.running ? `Finishing ${m.running} job${m.running === 1 ? "" : "s"}, then gets no more until you resume it` : "Gets no jobs until you resume it" };
  if (m.state === "offline") return { word: "Offline", text: "text-warn", dot: "bg-warn", sub: m.last_seen_at ? `Last seen ${relTime(m.last_seen_at)}` : "Never connected" };
  if (m.state === "joining") return { word: "Joining", text: "text-fg-2", dot: "bg-fg-3", sub: "Gets jobs once its helper connects" };
  if (m.state === "updating") return { word: "Updating", text: "text-fg-2", dot: "bg-fg-3", sub: m.update_error ? `Couldn't update: ${m.update_error}. Tries again in a few minutes` : "Gets jobs once it has this Loft's version" };
  return { word: "Online", text: "text-good", dot: "bg-good", sub: runningLine(m.running) };
}

/** Whether a job that waits asked for a Mac that is paused. Another Mac of that name may still take it. */
export function waitsForPaused(j: HeavyJob, helpers: HelperMac[]): boolean {
  const asked = helpers.filter((m) => m.name === j.only);
  return j.state === "waiting" && asked.length > 0 && asked.every((m) => m.paused);
}

/** "2 running", or "Nothing running". */
export const runningLine = (n: number) => (n ? `${n} running` : "Nothing running");

/** The most heavy jobs a Mac runs at once. */
export const MAX_AT_ONCE = 16;
export const AT_ONCE_REFUSED = `Jobs at once must be a whole number from 1 to ${MAX_AT_ONCE}`;

/** Why these limits of rented computers, as typed, can't be saved, as the server says it (settings.rs). */
export function rentRefused(computers: string, jobs: string, minutes: string): string | null {
  const whole = (typed: string, most: number) => (parseSlots(typed) ?? Infinity) <= most;
  if (!whole(computers, 5)) return "Computers at the same time must be a whole number from 1 to 5";
  if (!whole(jobs, 100)) return "Jobs to wait for must be a whole number from 1 to 100";
  return whole(minutes, 1440) ? null : "The longest wait must be a whole number of minutes from 1 to 1440";
}

/** How long a job waited, a helper computer got ready for it, and its command ran, each as in "waited 3m": only those it had,
 *  up to `now` for the one it is in. */
export function jobTimes(j: HeavyJob, now: number): string[] {
  const end = j.ended_at ? Date.parse(j.ended_at) : now;
  const part = (word: string, from: string, to: number) => `${word} ${fmtSpan((to - Date.parse(from)) / 1000)}`;
  /** One under a second isn't worth a word. */
  const long = (word: string, from: string, to: number) => (to - Date.parse(from) < 1000 ? [] : [part(word, from, to)]);
  if (!j.started_at) return long("waited", j.asked_at, end);
  const live = j.state === "running";
  const waited = long("waited", j.asked_at, Date.parse(j.started_at));
  // On this Mac its command starts at once.
  if (!j.helper) return [...waited, part(live ? "running" : "ran", j.started_at, end)];
  if (j.ran_at) return [...waited, ...long("got ready", j.started_at, Date.parse(j.ran_at)), part(live ? "running" : "ran", j.ran_at, end)];
  if (live) return [...waited, part("getting ready", j.started_at, end)];
  // Both together, for one saved without `ran_at`.
  return [...waited, ...long(j.ran_at === undefined ? "took" : "got ready", j.started_at, end)];
}

/** How many of the jobs that ended the page shows. */
export const FINISHED_SHOWN = 10;

/** How a job that ended did, in a word, with its colours. */
export function jobResult(j: HeavyJob): { word: string; text: string; dot: string } {
  if (j.state === "cancelled") return { word: "Cancelled", text: "text-fg-2", dot: "bg-fg-3" };
  if (j.state === "interrupted") return { word: "Interrupted", text: "text-warn", dot: "bg-warn" };
  return j.exit_code === 0 ? { word: "Done", text: "text-good", dot: "bg-good" } : { word: "Failed", text: "text-bad", dot: "bg-bad" };
}
