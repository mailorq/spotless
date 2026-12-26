// SPDX-License-Identifier: GPL-3.0-or-later
import { fireEvent, render, screen } from "@testing-library/react";
import { reloadPage } from "../ipc/window";
import { Guard } from "./Guard";

vi.mock("../ipc/window", () => ({
  windowFrame: () => "none",
  dragRegion: () => ({ "data-tauri-drag-region": "deep" }),
  appWindow: {},
  reloadPage: vi.fn(),
}));

function Failing({ fails }: { fails: boolean }) {
  if (fails) throw new Error("no such field");
  return <p>As it should be</p>;
}

it("leaves the edge of the window and a way back when a screen fails to render", () => {
  const log = vi.spyOn(console, "error").mockImplementation(() => {});
  const { rerender } = render(<Guard children={<Failing fails={false} />} />);
  expect(screen.getByText("As it should be")).toBeInTheDocument();
  rerender(<Guard children={<Failing fails />} />);
  expect(screen.getByRole("heading", { level: 1 })).toHaveFocus();
  expect(screen.getByRole("group", { name: "Window" }).closest("[data-tauri-drag-region='deep']")).not.toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Load the window again" }));
  expect(reloadPage).toHaveBeenCalledOnce();
  expect(log).toHaveBeenCalled();
  log.mockRestore();
});
