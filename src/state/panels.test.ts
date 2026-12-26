// SPDX-License-Identifier: GPL-3.0-or-later
import { COVERS, type PanelChoice, panelWidths, resized } from "./panels";

const NONE: PanelChoice = { library: null, covers: false, queue: null };
/** The narrowest window in which the areas lie beside each other, and a large one. */
const SMALL = 68.75;
const LARGE = 120;
const view = (choice: PanelChoice, width: number) => {
  const { library, queue } = panelWidths(choice, width, true);
  return width - 2 - library - queue;
};

describe("panelWidths", () => {
  it("has widths of its own until some are chosen", () => {
    expect(panelWidths(NONE, SMALL, true)).toMatchObject({ library: 15, queue: 21 });
    expect(panelWidths(NONE, LARGE, true)).toMatchObject({ library: 17.5, queue: 21 });
  });

  it("narrows the queue where the view needs the room, and gives it back in a larger window", () => {
    const chosen = { library: 26, covers: false, queue: 30 };
    expect(panelWidths(chosen, SMALL, true)).toMatchObject({ library: 26, queue: 16.75 });
    expect(view(chosen, SMALL)).toBe(24);
    expect(panelWidths(chosen, LARGE, true)).toMatchObject({ library: 26, queue: 30 });
  });

  it("never leaves less for the view than its least width, nor a panel over its limits", () => {
    for (let width = SMALL; width < 140; width += 3.7) {
      for (const library of [null, 14, 20, 26]) {
        for (const queue of [null, 16, 23, 30]) {
          for (const covers of [true, false]) {
            const choice = { library, covers, queue };
            const { most, ...shown } = panelWidths(choice, width, true);
            expect(view(choice, width)).toBeGreaterThanOrEqual(24);
            expect(shown.queue).toBeGreaterThanOrEqual(16);
            expect(shown.queue).toBeLessThanOrEqual(most.queue);
            expect(shown.library).toBeLessThanOrEqual(most.library);
            expect(most.library).toBeLessThanOrEqual(26);
            expect(most.queue).toBeLessThanOrEqual(30);
          }
        }
      }
    }
  });

  it("lets the library take the room of a queue that is closed", () => {
    expect(panelWidths(NONE, SMALL, true).most.library).toBe(21.75);
    expect(panelWidths(NONE, SMALL, false).most.library).toBe(26);
  });
});

describe("resized", () => {
  const small = { windowWidth: SMALL, queueOpen: true };
  const large = { windowWidth: LARGE, queueOpen: true };

  it("stops at the limits", () => {
    expect(resized(NONE, "library", 40, large)).toEqual({ ...NONE, library: 26 });
    expect(resized(NONE, "library", 40, small)).toEqual({ ...NONE, library: 21.75 });
    expect(resized(NONE, "library", 12, large)).toEqual({ ...NONE, library: 14 });
    expect(resized(NONE, "queue", 3, large)).toEqual({ ...NONE, queue: 16 });
    expect(resized(NONE, "queue", 50, large)).toEqual({ ...NONE, queue: 30 });
    expect(resized(NONE, "queue", 50, small)).toEqual({ ...NONE, queue: 27.75 });
  });

  it("turns the library into covers far below its least width, and back above it", () => {
    const chosen = { library: 20, covers: false, queue: null };
    const covers = resized(chosen, "library", 9.9, large);
    expect(covers).toEqual({ ...chosen, covers: true });
    expect(panelWidths(covers, LARGE, true).library).toBe(COVERS);
    expect(resized(covers, "library", 9.9, large)).toEqual(covers);
    expect(resized(covers, "library", 10, large)).toEqual({ ...chosen, library: 14 });
  });

  it("does not move the queue with the library when the window has narrowed it", () => {
    const chosen = { library: 26, covers: false, queue: 30 };
    const next = resized(chosen, "library", 18, small);
    expect(next).toEqual({ library: 18, covers: false, queue: 16.75 });
    expect(resized(chosen, "library", 18, large)).toEqual({ ...chosen, library: 18 });
  });
});

describe("what is kept", () => {
  const start = async (kept?: string) => {
    localStorage.clear();
    if (kept !== undefined) localStorage.setItem("spotless.panels", kept);
    vi.resetModules();
    return import("./panels");
  };

  it("comes back with the next start", async () => {
    const { usePanels, rememberPanels } = await start();
    expect(usePanels.getState()).toEqual(NONE);
    usePanels.setState({ library: 19.5, covers: true, queue: 28 });
    rememberPanels();
    const again = await start(localStorage.getItem("spotless.panels")!);
    expect(again.usePanels.getState()).toEqual({ library: 19.5, covers: true, queue: 28 });
  });

  it.each(["", "{", "null", "7", '"wide"', "[]", '{"library":"20","covers":1,"queue":{}}', '{"library":13.9,"queue":30.1}', '{"library":-1,"queue":1e9}'])(
    "falls back to its own widths for %j",
    async (kept) => {
      const { usePanels } = await start(kept);
      expect(usePanels.getState()).toEqual(NONE);
    },
  );

  it("keeps what is right beside what is damaged", async () => {
    const { usePanels } = await start('{"library":20,"covers":true,"queue":99}');
    expect(usePanels.getState()).toEqual({ library: 20, covers: true, queue: null });
  });
});
