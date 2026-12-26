// SPDX-License-Identifier: GPL-3.0-or-later
import { flushSync } from "react-dom";

/** The name of the moving cover in the stylesheet (`::view-transition-group(cover)`). */
const NAME = "cover";

function wanted(): boolean {
  if (typeof document.startViewTransition !== "function") return false;
  return !window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}

function name(element: HTMLElement | null, value: string) {
  if (element) element.style.viewTransitionName = value;
}

/**
 * Makes a change of the page in which a cover moves to another place: from the element that `find`
 * gives before the change to the one it gives after it. Without view transitions, and when motion
 * is unwelcome, the change is made at once.
 */
export function moveCover(change: () => void, find: () => HTMLElement | null) {
  if (!wanted()) {
    change();
    return;
  }
  const from = find();
  let to: HTMLElement | null = null;
  name(from, NAME);
  const transition = document.startViewTransition(() => {
    flushSync(change);
    // Two elements with one name would call the transition off.
    name(from, "");
    to = find();
    name(to, NAME);
  });
  const end = () => name(to, "");
  transition.finished.then(end, end);
}
