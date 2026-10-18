// SPDX-License-Identifier: GPL-3.0-or-later
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { collectProblems, lockedWorkspaceVersions, stripBom, workspaceVersion } from "./versions.mjs";

const read = (path) => stripBom(readFileSync(new URL(`../${path}`, import.meta.url), "utf8"));

function parseJson(path) {
  try {
    return JSON.parse(read(path));
  } catch (error) {
    console.error(`Cannot parse ${path}: ${error.message}`);
    process.exit(1);
  }
}

const packageLock = parseJson("package-lock.json");

const versions = {
  "Cargo.toml": workspaceVersion(read("Cargo.toml")),
  "package.json": parseJson("package.json").version,
  "package-lock.json": packageLock.version,
  "package-lock.json:root": packageLock.packages?.[""]?.version,
  "tauri.conf.json": parseJson("src-tauri/tauri.conf.json").version,
  ...lockedWorkspaceVersions(read("Cargo.lock")),
};

const crates = readdirSync(new URL("../crates", import.meta.url), { withFileTypes: true })
  .filter((entry) => entry.isDirectory() && existsSync(new URL(`../crates/${entry.name}/Cargo.toml`, import.meta.url)))
  .map((entry) => `spotless-${entry.name}`);

const problems = collectProblems(versions, [...crates, "spotless-app"]);

if (problems.length > 0) {
  for (const problem of problems) {
    console.error(problem);
  }
  process.exit(1);
}

console.log(versions["Cargo.toml"]);
