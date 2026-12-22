// SPDX-License-Identifier: GPL-3.0-or-later
import { act, fireEvent, render, screen } from "@testing-library/react";
import { useNoticeStore } from "../state/notices";
import { Notices } from "./Notices";

const store = () => useNoticeStore.getState();

describe("Notices", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    act(() => store().dismiss());
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it("shows a notice, announces it politely without taking the focus, and goes away", () => {
    render(
      <>
        <button type="button">Elsewhere</button>
        <Notices />
      </>,
    );
    const elsewhere = screen.getByRole("button", { name: "Elsewhere" });
    elsewhere.focus();
    act(() => store().say("Added 3 tracks"));
    expect(document.querySelector(".toast")).toHaveTextContent("Added 3 tracks");
    expect(screen.getByRole("status")).toBeEmptyDOMElement();
    act(() => vi.advanceTimersByTime(200));
    expect(screen.getByRole("status")).toHaveTextContent("Added 3 tracks");
    expect(screen.getByRole("alert")).toBeEmptyDOMElement();
    expect(document.activeElement).toBe(elsewhere);
    act(() => vi.advanceTimersByTime(5000));
    expect(document.querySelector(".toast")).toBeNull();
    act(() => vi.advanceTimersByTime(0));
    expect(screen.getByRole("status")).toBeEmptyDOMElement();
  });

  it("stays while it is pointed at and closes on request", () => {
    render(<Notices />);
    act(() => store().say("Added"));
    fireEvent.pointerEnter(document.querySelector(".toast")!);
    act(() => vi.advanceTimersByTime(60_000));
    expect(document.querySelector(".toast")).toHaveTextContent("Added");
    fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
    expect(document.querySelector(".toast")).toBeNull();
  });

  it("announces a failure as an alert and keeps it longer", () => {
    render(<Notices />);
    act(() => store().fail("listChanged"));
    act(() => vi.advanceTimersByTime(6000));
    expect(screen.getByRole("alert")).toHaveTextContent("The list has changed");
    expect(screen.getByRole("status")).toBeEmptyDOMElement();
    act(() => vi.advanceTimersByTime(6000));
    expect(document.querySelector(".toast")).toBeNull();
  });

  it("reads out what is plain to see without showing it, again when the words are the same", () => {
    render(<Notices />);
    act(() => store().announce("Position 2 of 5"));
    act(() => vi.advanceTimersByTime(200));
    expect(screen.getByRole("status")).toHaveTextContent("Position 2 of 5");
    expect(document.querySelector(".toast")).toBeNull();
    act(() => store().announce("Position 2 of 5"));
    expect(screen.getByRole("status")).toBeEmptyDOMElement();
    act(() => vi.advanceTimersByTime(200));
    expect(screen.getByRole("status")).toHaveTextContent("Position 2 of 5");
    act(() => store().say("Added"));
    act(() => vi.advanceTimersByTime(200));
    expect(screen.getByRole("status")).toHaveTextContent("Added");
    act(() => vi.advanceTimersByTime(6000));
    expect(screen.getByRole("status")).toBeEmptyDOMElement();
  });

  it("does not repeat a notice when an announcement after it is taken back", () => {
    render(<Notices />);
    act(() => store().fail("listChanged"));
    act(() => vi.advanceTimersByTime(200));
    expect(screen.getByRole("alert")).toHaveTextContent("The list has changed");
    let id = 0;
    act(() => (id = store().announce("2 tracks selected")));
    act(() => vi.advanceTimersByTime(200));
    expect(screen.getByRole("status")).toHaveTextContent("2 tracks selected");
    act(() => store().retract(id));
    expect(screen.getByRole("status")).toBeEmptyDOMElement();
    act(() => vi.advanceTimersByTime(1000));
    expect(screen.getByRole("alert")).toBeEmptyDOMElement();
    expect(document.querySelector(".toast")).toHaveTextContent("The list has changed");
  });

  it("gives the focus back when it is dismissed from the keyboard", () => {
    render(
      <main id="main" tabIndex={-1}>
        <button type="button">Elsewhere</button>
        <Notices />
      </main>,
    );
    const elsewhere = screen.getByRole("button", { name: "Elsewhere" });
    act(() => elsewhere.focus());
    act(() => store().say("Added"));
    act(() => screen.getByRole("button", { name: "Dismiss" }).focus());
    fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
    expect(document.activeElement).toBe(elsewhere);

    act(() => store().say("Added"));
    act(() => screen.getByRole("button", { name: "Dismiss" }).focus());
    elsewhere.remove();
    fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
    expect(document.activeElement).toHaveAttribute("id", "main");
  });

  it("does not blame a folder for a refused argument", () => {
    render(<Notices />);
    act(() => store().fail("invalidInput"));
    expect(document.querySelector(".toast")).toHaveTextContent("Something went wrong");
  });

  it("starts over with the next notice, also when it says the same", () => {
    render(<Notices />);
    act(() => store().say("Added"));
    act(() => vi.advanceTimersByTime(4000));
    act(() => store().say("Added"));
    expect(screen.getByRole("status")).toBeEmptyDOMElement();
    act(() => vi.advanceTimersByTime(4000));
    expect(screen.getByRole("status")).toHaveTextContent("Added");
    act(() => vi.advanceTimersByTime(1000));
    expect(document.querySelector(".toast")).toBeNull();
  });
});
