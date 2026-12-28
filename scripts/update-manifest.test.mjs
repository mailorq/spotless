// SPDX-License-Identifier: GPL-3.0-or-later
import { describe, expect, it } from "vitest";
import { manifest } from "./update-manifest.mjs";

const published = new Date("2026-12-27T00:00:00Z");
/** The layout of a signature file, without a real signature in it. */
const signature = (comment) => Buffer.from(`untrusted comment: x\nAAAA\ntrusted comment: ${comment}\nBBBB\n`).toString("base64");

describe("manifest of a release", () => {
  it("names the setup of the tag and carries its signature", () => {
    const signed = signature("timestamp:1\tfile:Spotless_1.2.3_x64-setup.exe\tversion:1.2.3");
    expect(manifest("Spotless_1.2.3_x64-setup.exe", `${signed}\n`, published)).toEqual({
      version: "1.2.3",
      pub_date: "2026-12-27T00:00:00.000Z",
      platforms: {
        "windows-x86_64-nsis": {
          signature: signed,
          url: "https://github.com/mailorq/spotless/releases/download/v1.2.3/Spotless_1.2.3_x64-setup.exe",
        },
      },
    });
  });

  it("carries the notes it is given, and none that are blank", () => {
    const signed = signature("timestamp:1\tversion:1.2.3");
    const setup = "Spotless_1.2.3_x64-setup.exe";
    expect(manifest(setup, signed, published, "Faster import.\n").notes).toBe("Faster import.");
    expect(manifest(setup, signed, published, " \n")).not.toHaveProperty("notes");
    expect(manifest(setup, signed, published)).not.toHaveProperty("notes");
  });

  it("refuses notes that were not saved as UTF-8", () => {
    const signed = signature("timestamp:1\tversion:1.2.3");
    const utf16 = Buffer.from("\uFEFFFaster import.", "utf16le").toString("utf8");
    expect(() => manifest("Spotless_1.2.3_x64-setup.exe", signed, published, utf16)).toThrow(/UTF-8/);
  });

  it("refuses a signature made for no version or another one", () => {
    const setup = "Spotless_1.2.3_x64-setup.exe";
    expect(() => manifest(setup, signature("timestamp:1\tfile:x"), published)).toThrow(/--app-version 1\.2\.3/);
    expect(() => manifest(setup, signature("timestamp:1\tversion:1.2.2"), published)).toThrow(/1\.2\.2/);
  });

  it("refuses a file that is not a setup of a release", () => {
    for (const name of ["Spotless_1.2.3_x64_en-US.msi", "Spotless Sandbox_1.2.3_x64-setup.exe", "setup.exe"]) {
      expect(() => manifest(name, signature("version:1.2.3"), published)).toThrow(/not the setup/);
    }
  });
});
