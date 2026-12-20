import { useEffect, useState } from "react";
import { Link } from "react-router";
import { ChevronRight } from "lucide-react";
import { api, type DiskWrites } from "../lib/api";
import { writesLine } from "../lib/diskWrites";

/** The This Mac menu's disk writes line (#1271), read when the menu opens, leading to the breakdown in Settings → Disk.
 *  Nothing where the server doesn't read them (Linux, Windows). */
export function DiskWritesRow({ onOpen }: { onOpen: () => void }) {
  const [w, setW] = useState<DiskWrites>(null);
  useEffect(() => {
    api.diskWrites().then(setW).catch(() => {});
  }, []);
  if (!w) return null;
  return (
    <Link to="/settings/mac#disk-writes" onClick={onOpen} data-disk-writes className="grid grid-cols-[74px_1fr_auto] items-center gap-2.5 rounded-lg border-t border-line px-3 py-2 text-[12.5px] hover:bg-white/[0.04]">
      <span className="text-fg-3">Disk writes</span>
      <span className="text-fg-2">{writesLine(w, new Date())}</span>
      <ChevronRight className="size-3 text-fg-3" aria-hidden />
    </Link>
  );
}
