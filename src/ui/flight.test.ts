// SPDX-License-Identifier: GPL-3.0-or-later
import { moveCover } from "./flight";

const nameOf = (id: string) => document.getElementById(id)?.style.viewTransitionName;
const cover = () => document.querySelector<HTMLElement>("#from, #to");
const change = () => {
  document.body.innerHTML = '<div id="to"></div>';
};

function reduceMotion(matches: boolean) {
  vi.stubGlobal("matchMedia", (query: string) => ({ matches: matches && query.includes("reduced-motion") }));
}

/** Stands for the browser: takes the picture of the old page, then runs the change. */
function supportTransitions(finished: Promise<void>) {
  const start = vi.fn((update: () => void) => {
    expect(nameOf("from")).toBe("cover");
    update();
    return { finished, ready: finished.then(() => {}) };
  });
  Object.defineProperty(document, "startViewTransition", { configurable: true, value: start });
  return start;
}

beforeEach(() => {
  document.body.innerHTML = '<div id="from"></div>';
  reduceMotion(false);
});

afterEach(() => {
  vi.unstubAllGlobals();
  Reflect.deleteProperty(document, "startViewTransition");
  document.body.innerHTML = "";
});

describe("moveCover", () => {
  it("makes the change at once where the browser has no view transitions", () => {
    moveCover(change, cover);
    expect(nameOf("to")).toBeFalsy();
    expect(document.getElementById("from")).toBeNull();
  });

  it("makes the change at once when motion is unwelcome", () => {
    const start = supportTransitions(Promise.resolve());
    reduceMotion(true);
    moveCover(change, cover);
    expect(start).not.toHaveBeenCalled();
    expect(document.getElementById("to")).not.toBeNull();
  });

  it.each([
    ["ended", () => Promise.resolve()],
    ["was called off", () => Promise.reject(new Error("skipped"))],
  ])("names the cover in its new place until the move %s", async (_, finished) => {
    supportTransitions(finished());
    moveCover(change, cover);
    expect(nameOf("to")).toBe("cover");
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(nameOf("to")).toBe("");
  });

  it("takes the name from a cover that stays on the page", () => {
    supportTransitions(new Promise(() => {}));
    const from = document.getElementById("from")!;
    moveCover(
      () => document.body.insertAdjacentElement("afterbegin", Object.assign(document.createElement("i"), { id: "to" })),
      cover,
    );
    expect(from.style.viewTransitionName).toBe("");
    expect(nameOf("to")).toBe("cover");
  });

  it("keeps the name for a move that begins before the last one has ended", async () => {
    const ends: (() => void)[] = [];
    Object.defineProperty(document, "startViewTransition", {
      configurable: true,
      value: (update: () => void) => {
        update();
        return { finished: new Promise<void>((resolve) => ends.push(resolve)), ready: Promise.resolve() };
      },
    });
    moveCover(change, cover);
    moveCover(() => {}, cover);
    ends[0]!();
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(nameOf("to")).toBe("cover");
    ends[1]!();
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(nameOf("to")).toBe("");
  });

  it("changes a page without a cover", () => {
    Object.defineProperty(document, "startViewTransition", {
      configurable: true,
      value: (update: () => void) => {
        update();
        return { finished: Promise.resolve(), ready: Promise.resolve() };
      },
    });
    const made = vi.fn();
    moveCover(made, () => null);
    expect(made).toHaveBeenCalledOnce();
  });
});
