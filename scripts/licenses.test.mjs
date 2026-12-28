// SPDX-License-Identifier: GPL-3.0-or-later
import { describe, expect, it } from "vitest";
import { findViolations, isAllowed } from "./licenses.mjs";

describe("isAllowed", () => {
  it.each(["MIT", "Apache-2.0", "(MIT OR Apache-2.0)", "MIT OR GPL-3.0", "(MIT AND Zlib)", "OFL-1.1"])(
    "accepts %s",
    (expression) => {
      expect(isAllowed(expression)).toBe(true);
    },
  );

  it.each([
    "GPL-3.0",
    "GPL-2.0-only",
    "AGPL-3.0-only",
    "MIT AND GPL-3.0",
    "(MIT AND GPL-3.0-only)",
    "GPL-3.0 AND MIT",
    "MIT*",
    "UNKNOWN",
    "UNLICENSED",
    "SEE LICENSE IN LICENSE",
    "MIT OR",
    "(MIT",
    "MIT)",
    "",
    undefined,
  ])("rejects %j", (expression) => {
    expect(isAllowed(expression)).toBe(false);
  });

  it("handles exceptions as part of the identifier", () => {
    const allowed = new Set(["Apache-2.0 WITH LLVM-exception"]);
    expect(isAllowed("Apache-2.0 WITH LLVM-exception", allowed)).toBe(true);
    expect(isAllowed("Apache-2.0", allowed)).toBe(false);
  });
});

describe("findViolations", () => {
  it("returns nothing for allowed packages", () => {
    expect(findViolations({ "a@1.0.0": { licenses: "MIT" }, "b@1.0.0": { licenses: "(Apache-2.0 OR MIT)" } })).toEqual([]);
  });

  it("reports compound, guessed and missing licenses", () => {
    const report = {
      "a@1.0.0": { licenses: "MIT AND GPL-3.0" },
      "b@1.0.0": { licenses: "MIT*" },
      "c@1.0.0": {},
      "d@1.0.0": { licenses: ["MIT", "GPL-2.0-only"] },
    };
    expect(findViolations(report)).toHaveLength(4);
  });
});
