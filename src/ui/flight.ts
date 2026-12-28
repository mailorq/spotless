// SPDX-License-Identifier: GPL-3.0-or-later
import { flushSync } from "react-dom";

/** The name of the moving cover in the stylesheet (`::view-transition-group(cover)`). */
const NAME = "cover";

function wanted(): boolean {
  if (typeof document.startViewTransition !== "function") return false;
  return !window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}

let named: HTMLElement | null = null;
let moves = 0;

/** Gives the name to one element and takes it from the last. Two with one name would call the move off. */
function name(element: HTMLElement | null) {
  if (named) named.style.viewTransitionName = "";
  named = element;
  if (named) named.style.viewTransitionName = NAME;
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
  const move = (moves += 1);
  name(find());
  const transition = document.startViewTransition(() => {
    flushSync(change);
    name(find());
  });
  // A move that begins before this one has ended calls it off and still needs the name.
  const end = () => {
    if (move === moves) name(null);
  };
  transition.finished.then(end, end);
  // Refused when the move is called off, which is no error: the change is made all the same.
  transition.ready.catch(() => {});
}
