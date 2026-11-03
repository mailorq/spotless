// SPDX-License-Identifier: GPL-3.0-or-later
import { formatSize } from "./size";

describe("formatSize", () => {
  it("picks the unit in steps of 1024 and keeps one decimal", () => {
    expect(formatSize(0, "en")).toBe("0 bytes");
    expect(formatSize(1023, "en")).toBe("1,023 bytes");
    expect(formatSize(1536, "en")).toBe("1.5 kB");
    expect(formatSize(5 * 1024 ** 3, "en")).toBe("5 GB");
    expect(formatSize(3.25 * 1024 ** 4, "ru")).toBe("3,3 ТБ");
    expect(formatSize(-5, "en")).toBe("0 bytes");
  });
});
