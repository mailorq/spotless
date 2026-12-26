// SPDX-License-Identifier: GPL-3.0-or-later
import { render, screen } from "@testing-library/react";
import { Brand } from "./Brand";

it("keeps its name for assistive technology where only the mark is seen", () => {
  const { container, rerender } = render(<Brand />);
  expect(screen.getByText("Spotless")).toHaveClass("brand__name");
  rerender(<Brand markOnly />);
  expect(screen.getByText("Spotless")).toHaveClass("visually-hidden");
  const mark = container.querySelector("img");
  expect(mark).toHaveAttribute("alt", "");
  expect(mark).toHaveAttribute("draggable", "false");
});
