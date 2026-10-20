// SPDX-License-Identifier: GPL-3.0-or-later
import { formatTime } from "./time";

describe("formatTime", () => {
  it("formats minutes and hours", () => {
    expect(formatTime(0)).toBe("0:00");
    expect(formatTime(5_999)).toBe("0:05");
    expect(formatTime(65_000)).toBe("1:05");
    expect(formatTime(3_600_000)).toBe("1:00:00");
    expect(formatTime(3_725_000)).toBe("1:02:05");
  });

  it("shows invalid values as zero", () => {
    expect(formatTime(null)).toBe("0:00");
    expect(formatTime(-10)).toBe("0:00");
    expect(formatTime(Number.NaN)).toBe("0:00");
  });
});
