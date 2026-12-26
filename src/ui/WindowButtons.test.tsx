// SPDX-License-Identifier: GPL-3.0-or-later
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { TitleBar } from "../app/TitleBar";
import { appWindow, type WindowFrame, windowFrame } from "../ipc/window";
import { useWindowStore } from "../state/window";
import { Dialog } from "./Dialog";
import { WindowButtons } from "./WindowButtons";

vi.mock("../ipc/window", () => {
  const frame = vi.fn<() => WindowFrame>();
  return {
    windowFrame: frame,
    dragRegion: () => (frame() === "system" ? {} : { "data-tauri-drag-region": "deep" }),
    appWindow: { minimize: vi.fn(), toggleMaximize: vi.fn(), close: vi.fn(), isMaximized: vi.fn() },
  };
});

const EDGE = "[data-tauri-drag-region='deep']";

beforeEach(() => {
  vi.mocked(windowFrame).mockReturnValue("none");
  useWindowStore.setState({ maximized: false });
});

it("minimizes, maximizes and closes the window by buttons with names", () => {
  render(<WindowButtons />);
  const group = within(screen.getByRole("group", { name: "Window" }));
  expect(group.getAllByRole("button").map((button) => button.getAttribute("aria-label"))).toEqual([
    "Minimize window",
    "Maximize window",
    "Close window",
  ]);
  fireEvent.click(group.getByRole("button", { name: "Minimize window" }));
  fireEvent.click(group.getByRole("button", { name: "Maximize window" }));
  fireEvent.click(group.getByRole("button", { name: "Close window" }));
  expect(appWindow.minimize).toHaveBeenCalledOnce();
  expect(appWindow.toggleMaximize).toHaveBeenCalledOnce();
  expect(appWindow.close).toHaveBeenCalledOnce();
});

it("offers to restore a window that is maximized, whoever did it", () => {
  render(<WindowButtons />);
  act(() => useWindowStore.setState({ maximized: true }));
  expect(screen.getByRole("button", { name: "Restore window" })).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Maximize window" })).toBeNull();
});

it("leaves the buttons to a system that has its own", () => {
  vi.mocked(windowFrame).mockReturnValue("buttons");
  const { container, rerender } = render(<TitleBar />);
  expect(screen.queryByRole("button")).toBeNull();
  expect(container.querySelector(EDGE)).not.toBeNull();
  vi.mocked(windowFrame).mockReturnValue("system");
  rerender(<TitleBar key="system" />);
  expect(container).toBeEmptyDOMElement();
});

it("keeps the edge of the window in reach while a dialog is open, and the dialog out of it", () => {
  render(
    <header data-tauri-drag-region="deep">
      <Dialog open onClose={vi.fn()} labelledBy="title">
        <h2 id="title">Settings</h2>
      </Dialog>
    </header>,
  );
  const dialog = screen.getByRole("dialog", { name: "Settings" });
  expect(within(dialog).getByRole("button", { name: "Close window" }).closest("[data-tauri-drag-region]")).toHaveClass("dialog__edge");
  expect(within(dialog).getByRole("heading").closest("[data-tauri-drag-region]")).toBe(dialog);
  expect(dialog).toHaveAttribute("data-tauri-drag-region", "false");
});
