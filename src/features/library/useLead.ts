// SPDX-License-Identifier: GPL-3.0-or-later
import { useLayoutEffect, useRef, useState } from "react";

/**
 * Measures the first child of a scroller, which scrolls away above the rows of a list, so that
 * the list knows where they start. When it grows or shrinks out of sight, the rows in sight stay
 * where they are.
 */
export function useLead() {
  const leadRef = useRef<HTMLDivElement | null>(null);
  const [height, setHeight] = useState(0);

  useLayoutEffect(() => {
    const lead = leadRef.current;
    const scroller = lead?.parentElement;
    if (!lead || !scroller) return;
    let last = lead.offsetHeight;
    setHeight(last);
    if (typeof ResizeObserver !== "function") return;
    const observer = new ResizeObserver(() => {
      const next = lead.offsetHeight;
      if (next !== last && scroller.scrollTop >= last) scroller.scrollTop += next - last;
      last = next;
      setHeight(next);
    });
    observer.observe(lead);
    return () => observer.disconnect();
  }, []);

  return { leadRef, height };
}
