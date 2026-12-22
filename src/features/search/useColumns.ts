// SPDX-License-Identifier: GPL-3.0-or-later
import { useCallback, useState } from "react";
import { remToPx } from "../../ui/useVirtualRows";

const CARD_REM = 12.5;
/** The gap between cards, as in the stylesheet (`.found__cards`). */
const GAP_REM = 0.5;

/** The columns measured last. Results that come back start with them, or their place would be off. */
let known = 1;

/** How many cards fit side by side in the element that gets the ref. */
export function useColumns() {
  const [columns, setColumns] = useState(known);
  const ref = useCallback((element: HTMLElement | null) => {
    if (element === null) return;
    const measure = () => {
      const gap = remToPx(GAP_REM);
      known = Math.max(1, Math.floor((element.clientWidth + gap) / (remToPx(CARD_REM) + gap)));
      setColumns(known);
    };
    measure();
    if (typeof ResizeObserver !== "function") return;
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, []);
  return { ref, columns };
}
