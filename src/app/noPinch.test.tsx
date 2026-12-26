// SPDX-License-Identifier: GPL-3.0-or-later
import { fireEvent, renderHook } from "@testing-library/react";
import { useNoPinch } from "./noPinch";

/** Whether the web view may do what it does with the wheel by itself. */
const wheel = (ctrlKey: boolean) => fireEvent.wheel(document.body, { ctrlKey, deltaY: 10 });

it("stops a pinch, which comes with a Ctrl that is not held, and nothing else", () => {
  const { unmount } = renderHook(() => useNoPinch());
  expect(wheel(false)).toBe(true);
  expect(wheel(true)).toBe(false);

  fireEvent.keyDown(document.body, { key: "Control", ctrlKey: true });
  expect(wheel(true)).toBe(true);
  fireEvent.keyUp(document.body, { key: "Control" });
  expect(wheel(true)).toBe(false);

  unmount();
  expect(wheel(true)).toBe(true);
});

it("forgets a Ctrl that was let go in another window", () => {
  renderHook(() => useNoPinch());
  fireEvent.keyDown(document.body, { key: "Control", ctrlKey: true });
  fireEvent.blur(window);
  expect(wheel(true)).toBe(false);
});
