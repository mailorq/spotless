// SPDX-License-Identifier: GPL-3.0-or-later
import type { Ref } from "react";
import { useT } from "../../i18n";
import { useTrackList } from "../../state/browse";
import { placeAt } from "../../state/reorder";
import { selectedRows, useSelectionStore } from "../../state/selection";

/** Marks where the dragged rows would go, and nothing where a drop would change nothing. */
export function DropLine({ slot, rowHeight }: { slot: number; rowHeight: number }) {
  const ids = useSelectionStore((store) => store.ids);
  const items = useTrackList((store) => store.items);
  const complete = useTrackList((store) => store.complete);
  if (placeAt(items, ids, slot, complete) === null) return null;
  return <div className="tracks__drop" style={{ transform: `translateY(${slot * rowHeight}px)` }} aria-hidden="true" />;
}

/** What is being dragged, next to the pointer. The drag moves it; until then it is out of sight. */
export function DragChip({ ref }: { ref: Ref<HTMLDivElement> }) {
  const { t, tn } = useT();
  const count = useSelectionStore((store) => store.ids.size);
  const text = count === 1 ? selectedRows()[0]?.track.title || t("track.unknownTitle") : tn("tracks.count", count);
  return (
    <div ref={ref} className="drag-chip" style={{ transform: "translate(-100vw, 0)" }} aria-hidden="true">
      {text}
    </div>
  );
}
