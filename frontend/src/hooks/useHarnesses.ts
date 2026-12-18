import { useEffect, useState } from "react";
import { api, type Harness, type HarnessId, type HarnessModel } from "../lib/api";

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

let cached: Harness[] | null = null;
let loading: Promise<Harness[]> | null = null;

function load(): Promise<Harness[]> {
  loading ??= api
    .harnesses()
    .catch(() => CLAUDE_ONLY)
    .then((hs) => (cached = hs.length ? hs : CLAUDE_ONLY));
  return loading;
}

/** The harnesses and their models, read once per page load and shared by every picker. Claude Code alone until read. */
export function useHarnesses(): Harness[] {
  const [hs, setHs] = useState<Harness[]>(cached ?? CLAUDE_ONLY);
  useEffect(() => {
    let live = true;
    void load().then((h) => live && setHs(h));
    return () => {
      live = false;
    };
  }, []);
  return hs;
}

export const harnessIn = (hs: Harness[], id: HarnessId): Harness => hs.find((h) => h.id === id) ?? hs[0];

/** The model `id` of `h`: one it lists, or a stand-in for one it doesn't (a full Claude model name set by hand). */
export function modelIn(h: Harness, id: string): HarnessModel {
  return h.models.find((m) => m.id === id) ?? { id, label: id || "Default", description: "", efforts: h.id === "claude" ? CLAUDE_EFFORTS : [] };
}
