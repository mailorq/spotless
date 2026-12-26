// SPDX-License-Identifier: GPL-3.0-or-later
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { licenseFiles, render, requireTexts, shippedCrates, withTexts } from "./third-party-licenses.mjs";

const registry = (name, version = "1.0.0") => ({
  id: `registry+https://example.test/index#${name}@${version}`,
  name,
  version,
  license: "MIT",
  repository: `https://example.test/${name}`,
  source: "registry+https://example.test/index",
  manifest_path: join("crates", `${name}-${version}`, "Cargo.toml"),
});

const edge = (target, ...kinds) => ({ pkg: target.id, dep_kinds: kinds.map((kind) => ({ kind, target: null })) });

describe("shippedCrates", () => {
  const app = { id: "path+file:///app#app@0.1.0", name: "app", version: "0.1.0", source: null, manifest_path: "app/Cargo.toml" };
  const own = { id: "path+file:///crate#own@0.1.0", name: "own", version: "0.1.0", source: null, manifest_path: "own/Cargo.toml" };
  const linked = registry("linked");
  const transitive = registry("transitive");
  const buildOnly = registry("build-only");
  const testOnly = registry("test-only");
  const both = registry("both");

  const metadata = {
    packages: [app, own, linked, transitive, buildOnly, testOnly, both],
    resolve: {
      root: app.id,
      nodes: [
        { id: app.id, deps: [edge(own, null), edge(linked, null), edge(buildOnly, "build"), edge(testOnly, "dev"), edge(both, "build", null)] },
        { id: own.id, deps: [] },
        { id: linked.id, deps: [edge(transitive, null)] },
        { id: transitive.id, deps: [] },
        { id: buildOnly.id, deps: [] },
        { id: testOnly.id, deps: [] },
        { id: both.id, deps: [] },
      ],
    },
  };

  it("lists the registry crates the binary links, and no workspace crates", () => {
    const names = shippedCrates(metadata).map((crate) => crate.name);
    expect(names.sort()).toEqual(["both", "linked", "transitive"]);
  });

  it("keeps the declared license and the source directory", () => {
    const crate = shippedCrates(metadata).find((entry) => entry.name === "linked");
    expect(crate).toMatchObject({
      version: "1.0.0",
      license: "MIT",
      repository: "https://example.test/linked",
      directory: join("crates", "linked-1.0.0"),
    });
  });

  it("does not follow a crate that is reached only through build or development edges", () => {
    const deep = registry("deep");
    const behindBuild = { ...metadata.resolve.nodes[4], deps: [edge(deep, null)] };
    const changed = {
      packages: [...metadata.packages, deep],
      resolve: { ...metadata.resolve, nodes: [...metadata.resolve.nodes.slice(0, 4), behindBuild, ...metadata.resolve.nodes.slice(5), { id: deep.id, deps: [] }] },
    };
    expect(shippedCrates(changed).map((crate) => crate.name)).not.toContain("deep");
  });
});

describe("licenseFiles", () => {
  it("picks license, copying and notice files and nothing else", () => {
    const directory = mkdtempSync(join(tmpdir(), "spotless-license-"));
    try {
      for (const name of ["LICENSE", "LICENSE-MIT", "license.md", "COPYING", "NOTICE", "UNLICENSE", "README.md", "licensed.rs", "Cargo.toml"]) {
        writeFileSync(join(directory, name), "text");
      }
      mkdirSync(join(directory, "LICENSES"));
      writeFileSync(join(directory, "LICENSE-HUGE"), "x".repeat(300 * 1024));
      const names = licenseFiles(directory).map((path) => path.slice(directory.length + 1));
      expect(names).toEqual(["COPYING", "LICENSE", "LICENSE-MIT", "NOTICE", "UNLICENSE", "license.md"]);
    } finally {
      rmSync(directory, { recursive: true, force: true });
    }
  });
});

describe("render", () => {
  const component = (name, text, extra = {}) => ({
    name,
    version: "1.0.0",
    license: "MIT",
    repository: null,
    texts: [text],
    ...extra,
  });

  it("prints a text once under every component that uses it", () => {
    const notice = render([component("b", "MIT text"), component("a", "MIT text"), component("c", "Apache text")]);
    expect(notice.split("MIT text")).toHaveLength(2);
    expect(notice).toContain("a 1.0.0 (MIT)\nb 1.0.0 (MIT)\n\nMIT text");
    expect(notice).toContain("c 1.0.0 (MIT)\n\nApache text");
  });

  it("does not depend on the order of its input", () => {
    const list = [component("b", "one"), component("a", "two"), component("c", "one")];
    expect(render([...list].reverse())).toBe(render(list));
  });
});

describe("requireTexts", () => {
  const component = (name, ...texts) => ({ name, version: "1.0.0", license: "MIT", texts });

  it("refuses to write a notice that lacks a text and names every component without one", () => {
    const list = [component("b"), component("fine", "text"), component("a")];
    expect(() => requireTexts(list)).toThrow("no license text for a 1.0.0 (MIT), b 1.0.0 (MIT)");
  });

  it("passes on components that all have a text", () => {
    const list = [component("a", "text")];
    expect(requireTexts(list)).toBe(list);
  });
});

describe("withTexts", () => {
  it("normalizes line endings and drops empty files", () => {
    const [entry] = withTexts([{ name: "a", files: ["one", "two"] }], (path) => (path === "one" ? "line\r\nnext\r\n\r\n" : "  \n"));
    expect(entry.texts).toEqual(["line\nnext"]);
  });
});
