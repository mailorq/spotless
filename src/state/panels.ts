// SPDX-License-Identifier: GPL-3.0-or-later
// The widths of the library and of the queue beside the open view, kept across starts. All of them
// are in rem, so that they follow the size of the text.
import { create } from "zustand";

const STORAGE_KEY = "spotless.panels";

export type Panel = "library" | "queue";

export const LIMITS: Record<Panel, { least: number; most: number }> = {
  library: { least: 14, most: 26 },
  queue: { least: 16, most: 30 },
};
/** The library with covers only. */
export const COVERS = 4.5;
/** A library that is dragged under this width shows covers only, and opens again above it. */
const COVERS_BELOW = 10;
const VIEW_LEAST = 24;
/** The edges of the shell with the gap beside the library, and the gap beside the queue. */
const EDGES = 1.5;
const GAP = 0.5;

/** What was chosen; null is the width it has without a choice. */
export interface PanelChoice {
  library: number | null;
  covers: boolean;
  queue: number | null;
}

/** What a window has room for. */
export interface PanelWidths extends Record<Panel, number> {
  /** How wide each of them can get beside the other one. */
  most: Record<Panel, number>;
}

const UNCHOSEN: PanelChoice = { library: null, covers: false, queue: null };

export const usePanels = create<PanelChoice>(stored);

const between = (least: number, value: number, most: number) => Math.min(most, Math.max(least, value));

/** The widths before the window has its say. */
function wanted({ library, covers, queue }: PanelChoice, windowWidth: number): Record<Panel, number> {
  return { library: covers ? COVERS : (library ?? between(15, 0.2 * windowWidth, 17.5)), queue: queue ?? 21 };
}

/**
 * The widths in a window of `windowWidth`. The open view keeps its least width and the queue gives
 * way for it; the library does not have to, since both limits fit where the queue lies beside it.
 */
export function panelWidths(choice: PanelChoice, windowWidth: number, queueOpen: boolean): PanelWidths {
  const { library, queue } = wanted(choice, windowWidth);
  const room = windowWidth - EDGES - VIEW_LEAST - (queueOpen ? GAP : 0);
  const shownQueue = between(LIMITS.queue.least, queue, room - library);
  return {
    library,
    queue: shownQueue,
    most: {
      library: Math.min(LIMITS.library.most, room - (queueOpen ? shownQueue : 0)),
      queue: Math.min(LIMITS.queue.most, room - library),
    },
  };
}

/** The choice after `panel` was given the width `to`. The other one stays as wide as it is seen. */
export function resized(
  choice: PanelChoice,
  panel: Panel,
  to: number,
  { windowWidth, queueOpen }: { windowWidth: number; queueOpen: boolean },
): PanelChoice {
  const shown = panelWidths(choice, windowWidth, queueOpen);
  const width = between(LIMITS[panel].least, to, shown.most[panel]);
  if (panel === "queue") return { ...choice, queue: width };
  const narrowed = queueOpen && shown.queue < wanted(choice, windowWidth).queue;
  const queue = narrowed ? shown.queue : choice.queue;
  return to < COVERS_BELOW ? { ...choice, covers: true, queue } : { covers: false, library: width, queue };
}

function isWidth(value: unknown, panel: Panel): value is number {
  return typeof value === "number" && value >= LIMITS[panel].least && value <= LIMITS[panel].most;
}

function stored(): PanelChoice {
  try {
    const value: unknown = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? "null");
    if (typeof value !== "object" || value === null) return UNCHOSEN;
    const { library, covers, queue } = value as Record<string, unknown>;
    return {
      library: isWidth(library, "library") ? library : null,
      covers: covers === true,
      queue: isWidth(queue, "queue") ? queue : null,
    };
  } catch {
    return UNCHOSEN;
  }
}

/** Keeps what is chosen now for the next start. */
export function rememberPanels() {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(usePanels.getState()));
  } catch {
    // The widths still apply until the application closes.
  }
}
