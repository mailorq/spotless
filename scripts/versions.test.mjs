// SPDX-License-Identifier: GPL-3.0-or-later
import { describe, expect, it } from "vitest";
import { collectProblems, isSemver, lockedWorkspaceVersions, workspaceVersion } from "./versions.mjs";

describe("workspaceVersion", () => {
  it("reads the version from [workspace.package]", () => {
    expect(workspaceVersion('[workspace]\nmembers = []\n\n[workspace.package]\nversion = "1.2.3"\nedition = "2024"\n')).toBe("1.2.3");
  });

  it("accepts single-quoted values and CRLF line endings", () => {
    expect(workspaceVersion("[workspace.package]\r\nversion = '1.2.3'\r\n")).toBe("1.2.3");
  });

  it("ignores a version key inside a multi-line string", () => {
    const toml = '[workspace.package]\ndescription = """\nversion = "9.9.9$(id)"\n"""\nversion = "0.1.0"\n';
    expect(workspaceVersion(toml)).toBe("0.1.0");
  });

  it("does not read a version from a later table", () => {
    const toml = '[workspace.package]\nedition = "2024"\n\n[workspace.metadata.x]\nversion = "9.9.9"\n';
    expect(workspaceVersion(toml)).toBeUndefined();
  });

  it("returns undefined without the section", () => {
    expect(workspaceVersion('[package]\nversion = "1.0.0"\n')).toBeUndefined();
  });
});

describe("isSemver", () => {
  it.each(["0.1.0", "1.2.3-rc.1", "1.2.3+build.5"])("accepts %s", (value) => {
    expect(isSemver(value)).toBe(true);
  });

  it.each(["0.1", "v0.1.0", "0.1.0$(echo X)", "0.1.0\nkey=value", undefined, "", "01.2.3", "1.02.3", "1.2.3-01", "1.2.3-a..b", "1.2.3+a..b"])("rejects %j", (value) => {
    expect(isSemver(value)).toBe(false);
  });
});

describe("collectProblems", () => {
  it("passes identical valid versions", () => {
    expect(collectProblems({ a: "0.1.0", b: "0.1.0" })).toEqual([]);
  });

  it("reports mismatches", () => {
    expect(collectProblems({ a: "0.1.0", b: "0.2.0" })).not.toEqual([]);
  });

  it("reports a workspace crate missing from the lock", () => {
    expect(collectProblems({ a: "0.1.0", "Cargo.lock:spotless-core": "0.1.0" }, ["spotless-core", "spotless-audio"])).toEqual([
      "Cargo.lock has no entry for spotless-audio",
    ]);
  });

  it("reports a missing value", () => {
    expect(collectProblems({ a: "0.1.0", b: undefined })).not.toEqual([]);
  });
});

describe("lockedWorkspaceVersions", () => {
  it("collects only spotless packages", () => {
    const lock = '[[package]]\nname = "serde"\nversion = "1.0.0"\n\n[[package]]\nname = "spotless-core"\nversion = "0.1.0"\n';
    expect(lockedWorkspaceVersions(lock)).toEqual({ "Cargo.lock:spotless-core": "0.1.0" });
  });
});
