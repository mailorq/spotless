// SPDX-License-Identifier: GPL-3.0-or-later
import { fireEvent, render, screen } from "@testing-library/react";
import { Menu } from "./Menu";

function renderMenu() {
  const onClose = vi.fn();
  const onSelect = vi.fn();
  render(
    <Menu
      label="Actions"
      x={20}
      y={30}
      onClose={onClose}
      items={[
        { key: "a", label: "First", onSelect },
        { key: "b", label: "Second", onSelect: () => {} },
        { key: "c", label: "Third", onSelect: () => {} },
      ]}
    />,
  );
  return { onClose, onSelect, menu: screen.getByRole("menu", { name: "Actions" }) };
}

describe("Menu", () => {
  it("focuses the first entry and moves with the arrow keys, Home and End", () => {
    const { menu } = renderMenu();
    expect(document.activeElement).toHaveTextContent("First");
    fireEvent.keyDown(menu, { key: "ArrowDown" });
    expect(document.activeElement).toHaveTextContent("Second");
    fireEvent.keyDown(menu, { key: "End" });
    expect(document.activeElement).toHaveTextContent("Third");
    fireEvent.keyDown(menu, { key: "ArrowDown" });
    expect(document.activeElement).toHaveTextContent("First");
    fireEvent.keyDown(menu, { key: "ArrowUp" });
    expect(document.activeElement).toHaveTextContent("Third");
    fireEvent.keyDown(menu, { key: "Home" });
    expect(document.activeElement).toHaveTextContent("First");
  });

  it("closes after a choice, on Escape and on Tab and gives the focus back", () => {
    const { menu, onClose, onSelect } = renderMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: "First" }));
    expect(onSelect).toHaveBeenCalledOnce();
    fireEvent.keyDown(menu, { key: "Escape" });
    fireEvent.keyDown(menu, { key: "Tab" });
    expect(onClose.mock.calls).toEqual([[true], [true], [true]]);
  });

  it.each([
    ["another window comes to the front", new Event("blur")],
    ["the window gets another size", new Event("resize")],
  ])("closes and gives the focus back when %s", (_, event) => {
    const { onClose } = renderMenu();
    fireEvent(window, event);
    expect(onClose.mock.calls).toEqual([[true]]);
  });

  it("closes without taking the focus back when the user clicks elsewhere", () => {
    const { onClose } = renderMenu();
    fireEvent.pointerDown(screen.getByRole("menuitem", { name: "Second" }));
    expect(onClose).not.toHaveBeenCalled();
    fireEvent.pointerDown(document.body);
    expect(onClose).toHaveBeenCalledWith(false);
  });
});
