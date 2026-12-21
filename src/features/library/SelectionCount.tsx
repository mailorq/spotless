// SPDX-License-Identifier: GPL-3.0-or-later
import { useEffect } from "react";
import { useT } from "../../i18n";
import { useNoticeStore } from "../../state/notices";
import { useSelectionStore } from "../../state/selection";

/** The count is read out once it rests: every row on the way there is announced by itself. */
const ANNOUNCE_AFTER_MS = 600;

/** How many rows are selected. One selected row speaks for itself. */
export function SelectionCount() {
  const { t, tn } = useT();
  const count = useSelectionStore((store) => store.ids.size);
  const selectingAll = useSelectionStore((store) => store.selectingAll);
  const announce = useNoticeStore((store) => store.announce);
  const text = selectingAll ? t("selection.loading") : count > 1 ? tn("selection.count", count) : "";

  useEffect(() => {
    if (text === "") return;
    const timer = setTimeout(() => announce(text), ANNOUNCE_AFTER_MS);
    return () => clearTimeout(timer);
  }, [text, announce]);

  return (
    <span className="tracks__selected" aria-hidden="true">
      {text}
    </span>
  );
}
