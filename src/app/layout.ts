// SPDX-License-Identifier: GPL-3.0-or-later
import { useSyncExternalStore } from "react";

/**
 * Window widths of the main screen. Wide: the library panel and the queue sit beside the list.
 * Medium: the panel shows covers only and the queue covers the list. Narrow: the panel slides
 * in and the queue fills the window. The values match the media queries in styles.css.
 */
export type Layout = "wide" | "medium" | "narrow";

const WIDE = "(min-width: 68.75em)";
const MEDIUM = "(min-width: 45em)";

function query(media: string): MediaQueryList | null {
  return typeof window.matchMedia === "function" ? window.matchMedia(media) : null;
}

function current(): Layout {
  if (query(WIDE)?.matches ?? true) return "wide";
  return query(MEDIUM)?.matches ? "medium" : "narrow";
}

function subscribe(onChange: () => void): () => void {
  const lists = [query(WIDE), query(MEDIUM)].filter((list) => list !== null);
  lists.forEach((list) => list.addEventListener("change", onChange));
  return () => lists.forEach((list) => list.removeEventListener("change", onChange));
}

export function useLayout(): Layout {
  return useSyncExternalStore(subscribe, current);
}
