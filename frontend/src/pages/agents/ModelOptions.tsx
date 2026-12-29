import type { Harness } from "../../lib/api";
import { modelsWith } from "../../hooks/useHarnesses";

/** The options of a model select: the newest of each family, `current` when `harness` doesn't list it, and the older
 *  versions in a group of their own. */
export function ModelOptions({ harness, current }: { harness: Harness; current?: string }) {
  const older = harness.older ?? [];
  const newest = current === undefined || older.some((m) => m.id === current) ? harness.models : modelsWith(harness, current);
  const option = (m: { id: string; label: string }) => <option key={m.id} value={m.id}>{m.label}</option>;
  return (
    <>
      {newest.map(option)}
      {older.length > 0 && <optgroup label="Older versions">{older.map(option)}</optgroup>}
    </>
  );
}
