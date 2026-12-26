// SPDX-License-Identifier: GPL-3.0-or-later
import { act, fireEvent, render, screen } from "@testing-library/react";
import { useRef } from "react";
import { usePanels } from "../state/panels";
import { Divider, usePanelWidths } from "./Divider";

const NONE = { library: null, covers: false, queue: null };
let frames: FrameRequestCallback[] = [];
const capture = { set: vi.fn(), release: vi.fn() };

function Areas({ beside = true }: { beside?: boolean }) {
  const ref = useRef<HTMLDivElement>(null);
  usePanelWidths(ref, beside, true);
  return (
    <div ref={ref} data-testid="shell">
      <Divider panel="library" queueOpen />
      <Divider panel="queue" queueOpen />
    </div>
  );
}

const divider = (name: string) => screen.getByRole("separator", { name: `Width of the ${name}` });
const value = (name: string) => Number(divider(name).getAttribute("aria-valuenow"));
const widths = () => {
  const { style } = screen.getByTestId("shell");
  return [style.getPropertyValue("--panel-width"), style.getPropertyValue("--queue-width")];
};
const nextFrame = () => act(() => frames.splice(0).forEach((frame) => frame(0)));
const press = (name: string, key: string, more = {}) => fireEvent.keyDown(divider(name), { key, ...more });
const stored = () => JSON.parse(localStorage.getItem("spotless.panels") ?? "null") as unknown;
function resizeWindow(width: number) {
  window.innerWidth = width;
  fireEvent(window, new Event("resize"));
}
const down = (name: string, x: number) => fireEvent.pointerDown(divider(name), { pointerId: 1, button: 0, clientX: x });
const moveTo = (name: string, x: number) => {
  fireEvent.pointerMove(divider(name), { pointerId: 1, buttons: 1, clientX: x });
  nextFrame();
};

beforeEach(() => {
  localStorage.clear();
  usePanels.setState(NONE);
  window.innerWidth = 1600;
  frames = [];
  vi.stubGlobal("requestAnimationFrame", (frame: FrameRequestCallback) => frames.push(frame));
  vi.stubGlobal("cancelAnimationFrame", () => frames.splice(0));
  capture.set.mockReset();
  capture.release.mockReset();
  let captured = false;
  Object.assign(HTMLElement.prototype, {
    setPointerCapture: capture.set.mockImplementation(() => void (captured = true)),
    releasePointerCapture: capture.release.mockImplementation(() => void (captured = false)),
    hasPointerCapture: () => captured,
  });
});

afterEach(() => {
  vi.unstubAllGlobals();
  for (const name of ["setPointerCapture", "releasePointerCapture", "hasPointerCapture"]) {
    Reflect.deleteProperty(HTMLElement.prototype, name);
  }
});

describe("the dividers", () => {
  it("say what they change, how far it goes and how", () => {
    render(<Areas />);
    expect(divider("library")).toHaveAttribute("aria-orientation", "vertical");
    expect(divider("library")).toHaveAttribute("aria-controls", "library-panel");
    expect(divider("queue")).toHaveAttribute("aria-controls", "queue-panel");
    expect(divider("library")).toHaveAttribute("aria-valuemin", "14");
    expect(divider("library")).toHaveAttribute("aria-valuemax", "26");
    expect(value("library")).toBe(18);
    expect(value("queue")).toBe(21);
    expect(divider("library")).toHaveAccessibleDescription(/arrow keys.*Enter shows only the covers/);
    expect(divider("queue")).toHaveAccessibleDescription(/arrow keys/);
    expect(divider("queue")).not.toHaveAccessibleDescription(/Enter/);
  });

  it("give the width to the shell before it is seen, and take it back where the areas do not lie beside each other", () => {
    usePanels.setState({ library: 20, covers: false, queue: 25 });
    const { rerender } = render(<Areas />);
    expect(widths()).toEqual(["20rem", "25rem"]);
    rerender(<Areas beside={false} />);
    expect(widths()).toEqual(["", ""]);
  });

  it("follow the pointer once a frame, from the place where it went down", () => {
    render(<Areas />);
    down("library", 285);
    expect(capture.set).toHaveBeenCalledWith(1);
    fireEvent.pointerMove(divider("library"), { pointerId: 1, buttons: 1, clientX: 290 });
    fireEvent.pointerMove(divider("library"), { pointerId: 1, buttons: 1, clientX: 301 });
    expect(frames).toHaveLength(1);
    expect(widths()[0]).toBe("17.5rem");
    nextFrame();
    expect(widths()).toEqual(["18.5rem", "21rem"]);
    fireEvent.pointerMove(divider("library"), { pointerId: 2, buttons: 1, clientX: 900 });
    expect(frames).toHaveLength(0);
    expect(stored()).toBeNull();
    // What came after the last frame counts too.
    fireEvent.pointerMove(divider("library"), { pointerId: 1, buttons: 1, clientX: 317 });
    fireEvent.pointerUp(divider("library"), { pointerId: 1 });
    expect(widths()[0]).toBe("19.5rem");
    expect(capture.release).toHaveBeenCalledWith(1);
    expect(stored()).toEqual({ library: 19.5, covers: false, queue: null });
    moveTo("library", 400);
    expect(widths()[0]).toBe("19.5rem");
  });

  it("widen the queue to the left", () => {
    render(<Areas />);
    down("queue", 1000);
    moveTo("queue", 936);
    expect(widths()).toEqual(["17.5rem", "25rem"]);
    moveTo("queue", -500);
    expect(widths()[1]).toBe("30rem");
    moveTo("queue", 5000);
    expect(widths()[1]).toBe("16rem");
    fireEvent.pointerUp(divider("queue"), { pointerId: 1 });
  });

  it("turn the library into covers and back in one drag", () => {
    render(<Areas />);
    down("library", 285);
    moveTo("library", 60);
    expect(widths()[0]).toBe("4.5rem");
    expect(divider("library")).toHaveAttribute("aria-valuetext", "Covers only");
    moveTo("library", 210);
    expect(widths()[0]).toBe("14rem");
    expect(divider("library")).not.toHaveAttribute("aria-valuetext");
    moveTo("library", 0);
    fireEvent.pointerUp(divider("library"), { pointerId: 1 });
    // Enter opens it with the width it had before the drag.
    press("library", "Enter");
    expect(widths()[0]).toBe("17.5rem");
  });

  it("put the width back with Escape, which reaches nothing else", () => {
    const outside = vi.fn();
    window.addEventListener("keydown", outside);
    usePanels.setState({ library: 20, covers: false, queue: null });
    render(<Areas />);
    down("library", 320);
    moveTo("library", 40);
    expect(widths()[0]).toBe("4.5rem");
    fireEvent.pointerMove(divider("library"), { pointerId: 1, buttons: 1, clientX: 400 });
    fireEvent.keyDown(document.body, { key: "Escape" });
    expect(widths()[0]).toBe("20rem");
    expect(outside).not.toHaveBeenCalled();
    nextFrame();
    moveTo("library", 400);
    expect(widths()[0]).toBe("20rem");
    window.removeEventListener("keydown", outside);
  });

  it.each([
    ["the pointer is lost", () => fireEvent.lostPointerCapture(divider("queue"))],
    ["the window loses the focus", () => fireEvent.blur(window)],
    ["the button was let go unseen", () => fireEvent.pointerMove(divider("queue"), { pointerId: 1, buttons: 0, clientX: 700 })],
  ])("end cleanly when %s", (_, lose) => {
    render(<Areas />);
    down("queue", 1000);
    moveTo("queue", 968);
    expect(divider("queue")).toHaveClass("divider--moving");
    lose();
    expect(divider("queue")).not.toHaveClass("divider--moving");
    expect(stored()).toMatchObject({ queue: 23 });
    moveTo("queue", 900);
    expect(widths()[1]).toBe("23rem");
  });

  it("end when they leave the page in the middle of a drag", () => {
    const { unmount } = render(<Areas />);
    down("queue", 1000);
    moveTo("queue", 968);
    unmount();
    expect(stored()).toMatchObject({ queue: 23 });
  });

  it("move by the keys", () => {
    usePanels.setState({ library: 20, covers: false, queue: 20 });
    render(<Areas />);
    press("library", "ArrowRight");
    expect(widths()[0]).toBe("21rem");
    press("library", "ArrowLeft", { shiftKey: true });
    expect(widths()[0]).toBe("17rem");
    press("library", "Home");
    expect(widths()[0]).toBe("14rem");
    press("library", "ArrowLeft");
    expect(widths()[0]).toBe("14rem");
    press("library", "End");
    expect(widths()[0]).toBe("26rem");
    press("queue", "ArrowLeft");
    expect(widths()[1]).toBe("21rem");
    press("queue", "ArrowRight", { shiftKey: true });
    expect(widths()[1]).toBe("17rem");
    press("queue", "End");
    expect(widths()[1]).toBe("30rem");
    press("queue", "Home");
    expect(widths()[1]).toBe("16rem");
    expect(press("queue", "Enter")).toBe(true);
    expect(stored()).toEqual({ library: 26, covers: false, queue: 16 });
    // These skip tracks.
    expect(press("library", "ArrowLeft", { ctrlKey: true })).toBe(true);
    expect(widths()).toEqual(["26rem", "16rem"]);
  });

  it("open the library out of its covers by Enter and by the keys that widen it", () => {
    usePanels.setState({ library: 20, covers: false, queue: null });
    render(<Areas />);
    press("library", "Enter");
    expect(widths()[0]).toBe("4.5rem");
    expect(stored()).toEqual({ library: 20, covers: true, queue: null });
    press("library", "ArrowLeft");
    expect(widths()[0]).toBe("4.5rem");
    press("library", "Enter");
    expect(widths()[0]).toBe("20rem");
    press("library", "Enter");
    press("library", "ArrowRight");
    expect(widths()[0]).toBe("14rem");
  });

  it.each([
    ["a double click", (name: string) => fireEvent.doubleClick(divider(name))],
    ["Delete", (name: string) => press(name, "Delete")],
  ])("get their first width back by %s", (_, restore) => {
    usePanels.setState({ library: 20, covers: true, queue: 28 });
    render(<Areas />);
    restore("library");
    expect(widths()).toEqual(["17.5rem", "28rem"]);
    restore("queue");
    expect(widths()).toEqual(["17.5rem", "21rem"]);
    expect(stored()).toEqual(NONE);
  });

  it("keep the chosen width while a small window has no room for it", () => {
    usePanels.setState({ library: 26, covers: false, queue: 30 });
    render(<Areas />);
    act(() => resizeWindow(1100));
    expect(widths()).toEqual(["26rem", "16.75rem"]);
    expect(divider("library")).toHaveAttribute("aria-valuemax", "26");
    act(() => resizeWindow(1600));
    expect(widths()).toEqual(["26rem", "30rem"]);
  });

  it("say no width beyond the most they say", () => {
    render(<Areas />);
    act(() => resizeWindow(1100));
    for (const name of ["library", "queue"]) {
      act(() => usePanels.setState(NONE));
      press(name, "End");
      expect(value(name)).toBe(Number(divider(name).getAttribute("aria-valuemax")));
    }
  });

  it("leave the focus where it is when they are taken by the pointer", () => {
    render(<Areas />);
    expect(fireEvent.mouseDown(divider("library"))).toBe(false);
    fireEvent.pointerDown(divider("library"), { pointerId: 1, button: 2 });
    expect(capture.set).not.toHaveBeenCalled();
  });
});
