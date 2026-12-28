// SPDX-License-Identifier: GPL-3.0-or-later
import { mockConvertFileSrc } from "@tauri-apps/api/mocks";
import { coverAddress } from "./covers";

describe("the address of a cover", () => {
  const cover = "0f".repeat(32);

  it("names the small and the large picture in the scheme the window may load", () => {
    mockConvertFileSrc("windows");
    expect(coverAddress(cover, "large")).toBe(`http://cover.localhost/${cover}`);
    expect(coverAddress(cover, "small")).toBe(`http://cover.localhost/${cover}-small`);
    mockConvertFileSrc("linux");
    expect(coverAddress(cover, "small")).toBe(`cover://localhost/${cover}-small`);
  });
});
