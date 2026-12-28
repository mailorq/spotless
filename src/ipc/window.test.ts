// SPDX-License-Identifier: GPL-3.0-or-later
import { windowFrame } from "./window";

it("knows what is around the page from the web view of the system", () => {
  const common = "AppleWebKit/537.36 (KHTML, like Gecko)";
  expect(windowFrame(`Mozilla/5.0 (Windows NT 10.0; Win64; x64) ${common} Chrome/159.0.0.0 Safari/537.36 Edg/159.0.0.0`)).toBe("none");
  expect(windowFrame(`Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) ${common}`)).toBe("buttons");
  expect(windowFrame(`Mozilla/5.0 (X11; Linux x86_64) ${common} Version/18.0 Safari/605.1.15`)).toBe("system");
});
