// SPDX-License-Identifier: GPL-3.0-or-later
import { applyTheme, storedTheme, useThemeStore } from "./theme";

describe("theme", () => {
  afterEach(() => {
    localStorage.clear();
    applyTheme("system");
  });

  it("follows the system until a theme is chosen", () => {
    expect(storedTheme()).toBe("system");
    useThemeStore.getState().setTheme("dark");
    expect(document.documentElement.dataset.theme).toBe("dark");
    expect(storedTheme()).toBe("dark");
    useThemeStore.getState().setTheme("system");
    expect(document.documentElement.dataset.theme).toBeUndefined();
  });

  it("ignores invalid stored values", () => {
    localStorage.setItem("spotless.theme", "neon");
    expect(storedTheme()).toBe("system");
  });
});
