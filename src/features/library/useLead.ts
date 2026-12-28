// SPDX-License-Identifier: GPL-3.0-or-later
import { type ReactNode, useCallback, useLayoutEffect, useRef, useState } from "react";
import { onResize } from "../../ui/onResize";

/**
 * Measures `lead`, the first child of a scroller, which scrolls away above the rows of a list, so
 * that the list knows where they start. When it grows or shrinks out of sight, the rows in sight
 * stay where they are.
 */
export function useLead(lead: ReactNode) {
  const leadRef = useRef<HTMLDivElement | null>(null);
  const last = useRef<number | null>(null);
  const [height, setHeight] = useState(0);

  const measure = useCallback(() => {
    const element = leadRef.current;
    const scroller = element?.parentElement;
    if (!element || !scroller) return;
    const next = element.offsetHeight;
    if (last.current !== null && next !== last.current && scroller.scrollTop >= last.current) {
      scroller.scrollTop += next - last.current;
    }
    last.current = next;
    setHeight(next);
  }, []);

  useLayoutEffect(measure, [measure, lead]);

  // The width of the view changes it too.
  useLayoutEffect(() => (leadRef.current ? onResize(leadRef.current, measure) : undefined), [measure]);

  return { leadRef, height };
}
