// SPDX-License-Identifier: GPL-3.0-or-later
import { track } from "../../test-fixtures";
import { formatQuality } from "./quality";

describe("formatQuality", () => {
  it("describes the real codec and quality in the interface language", () => {
    const flac = track("a");
    const mp3 = track("b", { codec: "mp3", lossless: false, bitrateKbps: 192, sampleRateHz: 48_000 });
    expect(formatQuality(flac, "en")).toBe("FLAC 44.1 kHz");
    expect(formatQuality(mp3, "en")).toBe("MP3 192 kbps 48 kHz");
    expect(formatQuality(flac, "ru")).toBe("FLAC 44,1 кГц");
    expect(formatQuality(mp3, "ru")).toBe("MP3 192 кбит/с 48 кГц");
  });
});
