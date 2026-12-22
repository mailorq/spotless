// SPDX-License-Identifier: GPL-3.0-or-later
import { useT } from "../../i18n";
import { useSelectionStore } from "../../state/selection";
import { useRestingAnnouncement } from "./useRestingAnnouncement";

/** How many rows are selected. One selected row speaks for itself. */
export function SelectionCount() {
  const { t, tn } = useT();
  const count = useSelectionStore((store) => store.ids.size);
  const selectingAll = useSelectionStore((store) => store.selectingAll);
  const text = selectingAll ? t("selection.loading") : count > 1 ? tn("selection.count", count) : "";
  // Every row on the way to a selection is read out by itself.
  useRestingAnnouncement(text);

  return (
    <span className="tracks__selected" aria-hidden="true">
      {text}
    </span>
  );
}
