// SPDX-License-Identifier: GPL-3.0-or-later
import { updatesSupported } from "./platform";

describe("updates by platform", () => {
  it.each([
    ["Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Edg/140.0", true],
    ["Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15", false],
    ["Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15", false],
  ])("%s", (agent, supported) => {
    expect(updatesSupported(agent)).toBe(supported);
  });
});
