// SPDX-License-Identifier: GPL-3.0-or-later
import { render, screen } from "@testing-library/react";
import { App } from "./App";

describe("App", () => {
  it("renders the application title as a level 1 heading", () => {
    render(<App />);
    expect(screen.getByRole("heading", { level: 1, name: "Spotless" })).toBeInTheDocument();
  });
});
