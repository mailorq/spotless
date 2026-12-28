// SPDX-License-Identifier: GPL-3.0-or-later
import { useCallback, useState } from "react";
import { onResize } from "./onResize";
import { remToPx } from "./useVirtualRows";

/**
 * Whether the element with the ref is at least `rem` wide, for what a container query cannot
 * decide: the columns that a table tells a screen reader about.
 */
export function useRoomFor(rem: number) {
  const [room, setRoom] = useState(true);
  const ref = useCallback(
    (element: HTMLElement | null) => {
      if (element === null) return;
      const measure = () => setRoom(element.clientWidth === 0 || element.clientWidth >= remToPx(rem));
      measure();
      return onResize(element, measure);
    },
    [rem],
  );
  return { ref, room };
}
