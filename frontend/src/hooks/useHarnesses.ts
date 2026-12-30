import { api, type Harness, type HarnessId, type HarnessModel } from "../lib/api";
import { createLiveList } from "./liveList";

const CLAUDE_EFFORTS = ["low", "medium", "high", "xhigh", "max"];

/** What a server from before harnesses offers: Claude Code and its four models. */
export const CLAUDE_ONLY: Harness[] = [
  {
    id: "claude",
    label: "Claude Code",
    installed: true,
    models: [
      { id: "sonnet", label: "Sonnet", description: "Balanced", efforts: CLAUDE_EFFORTS },
      { id: "opus", label: "Opus", description: "Most capable", efforts: CLAUDE_EFFORTS },
      { id: "fable", label: "Fable", description: "Frontier", efforts: CLAUDE_EFFORTS },
      { id: "haiku", label: "Haiku", description: "Fastest", efforts: CLAUDE_EFFORTS },
    ],
  },
];

// The server sends the whole list when Claude Code names its models anew, after an update, say.
const harnessesList = createLiveList<Harness>(api.harnesses, (hs, e) => (e.type === "harnesses" ? e.harnesses : hs));

/** The harnesses and their models, kept current and shared by every picker. Claude Code alone until read. */
export function useHarnesses(): Harness[] {
  const { items } = harnessesList.use();
  return items?.length ? items : CLAUDE_ONLY;
}

export const harnessIn = (hs: Harness[], id: HarnessId): Harness => hs.find((h) => h.id === id) ?? hs[0];

/** The model `id` of `h`: one it lists, an older version included, or a stand-in for one it doesn't (a full Claude model name set by hand), named
 *  as Claude Code names it when it knows it. */
export function modelIn(h: Harness, id: string): HarnessModel {
  const name = h.names?.[id];
  return [...h.models, ...(h.older ?? [])].find((m) => m.id === id) ?? { id, label: name ?? (id || "Default"), description: name ? id : "", efforts: h.id === "claude" ? CLAUDE_EFFORTS : [] };
}

/** The models to pick from on `h`: the newest of each family, and the current one when it isn't among them. */
export const modelsWith = (h: Harness, current: string): HarnessModel[] =>
  h.models.some((m) => m.id === current) ? h.models : [...h.models, modelIn(h, current)];

/** What becomes of an agent on the model `id` when a newer version comes out; nothing where `h` has no older ones. A short name
 *  ("opus", or "opus[1m]" set by hand) is one word; a full one has its version in it. */
export const versionNote = (h: Harness, id: string): string =>
  !h.older?.length || id === "" ? "" : /^[a-z]+(\[|$)/.test(id) ? "Follows the newest version" : "Stays on this version";

/** An effort as the pickers show it; "" is the model's own. */
export const effortLabel = (e: string) => (e === "" ? "Default" : e === "xhigh" ? "Extra high" : e[0].toUpperCase() + e.slice(1));
