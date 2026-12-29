import { useEffect, useState, type ReactNode } from "react";
import { api } from "../lib/api";
import { mergeOf, mergeWords, stillOffered, type NeedsYouItem } from "../lib/needsYou";
import { useAction } from "../lib/useAction";
import { Branches } from "./Branches";
import { ConfirmDialog } from "./Dialog";

/** The second click of a double click comes within this: macOS's and Windows' default. */
const DOUBLE_CLICK_MS = 500;

/** Merge of a Needs you item, on Needs you and on the Home: `ask` opens the confirm, which names the method and the
 *  branch it goes into, as the pull request card's does. It lives beside the list, not in the card, so it can say why
 *  when the item leaves the list or changes while it's open: then it merges nothing. `items` is the list now;
 *  `onRefused` reads it again after the server said no. */
export function useMergeConfirm(items: NeedsYouItem[] | undefined, onMerged: (item: NeedsYouItem) => void, onRefused: () => void): { ask: (item: NeedsYouItem) => void; dialog: ReactNode } {
  const [asked, setAsked] = useState<NeedsYouItem | null>(null);
  return {
    ask: setAsked,
    dialog: asked && (
      <MergeConfirm
        item={asked}
        offered={stillOffered(asked, items ?? [])}
        onClose={() => setAsked(null)}
        onMerged={() => {
          setAsked(null);
          onMerged(asked);
        }}
        onRefused={onRefused}
      />
    ),
  };
}

function MergeConfirm({ item, offered, onClose, onMerged, onRefused }: { item: NeedsYouItem; offered: boolean; onClose: () => void; onMerged: () => void; onRefused: () => void }) {
  const merging = useAction();
  const words = mergeWords(item);
  // The clicks just after it opens belong to the press that opened it: a double click on Merge neither confirms nor closes
  // it. A key's click has no `detail`, so the keyboard never waits.
  useEffect(() => {
    const swallow = (e: MouseEvent) => {
      if (e.detail === 0) return;
      e.preventDefault();
      e.stopPropagation();
    };
    const stop = () => window.removeEventListener("click", swallow, true);
    window.addEventListener("click", swallow, true);
    const timer = setTimeout(stop, DOUBLE_CLICK_MS);
    return () => {
      clearTimeout(timer);
      stop();
    };
  }, []);
  const merge = () =>
    merging.run(async () => {
      try {
        // What was on screen as Merge was pressed: the server refuses one that differs by now.
        await api.needsYouCall(mergeOf(item)!);
      } catch (e) {
        onRefused();
        throw e;
      }
      onMerged();
    });
  // While it merges, the item leaving the list is the merge going through.
  const gone = !offered && !merging.busy;
  return (
    <ConfirmDialog
      title={words.title}
      body={
        <div className="space-y-3" data-merge-confirm>
          <p>{words.what}</p>
          {item.branches && <Branches from={item.branches.from} into={item.branches.into} wrap className="font-mono text-[11px]" />}
          {gone && !merging.error && <p role="alert" className="text-warn">It changed or isn't ready to merge any more, so nothing was merged. Close this and check it again.</p>}
        </div>
      }
      confirmLabel={words.confirm}
      pendingLabel="Merging…"
      pending={merging.busy}
      disabled={gone}
      error={merging.error}
      onConfirm={merge}
      // It can't be taken back once sent: it closes when the server answers.
      onClose={() => !merging.busy && onClose()}
    />
  );
}
