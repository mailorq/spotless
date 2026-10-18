// SPDX-License-Identifier: GPL-3.0-or-later

const SEMVER =
  /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-((?:0|[1-9]\d*|\d*[a-zA-Z-][0-9a-zA-Z-]*)(?:\.(?:0|[1-9]\d*|\d*[a-zA-Z-][0-9a-zA-Z-]*))*))?(?:\+([0-9a-zA-Z-]+(?:\.[0-9a-zA-Z-]+)*))?$/;

export const isSemver = (value) => typeof value === "string" && SEMVER.test(value);

export const stripBom = (text) => (text.charCodeAt(0) === 0xfeff ? text.slice(1) : text);

// Multi-line TOML strings can contain lines that look like keys, so they are removed before key lookup.
const withoutMultilineStrings = (toml) => toml.replace(/"""[\s\S]*?"""|'''[\s\S]*?'''/g, '""');

export function workspaceVersion(cargoToml) {
  const cleaned = withoutMultilineStrings(stripBom(cargoToml));
  const start = cleaned.search(/^\[workspace\.package\][ \t]*\r?$/m);
  if (start === -1) {
    return undefined;
  }
  const body = cleaned.slice(start).split(/\r?\n/).slice(1);
  const end = body.findIndex((line) => /^\[/.test(line));
  const section = (end === -1 ? body : body.slice(0, end)).join("\n");
  return section.match(/^version\s*=\s*(?:"([^"]+)"|'([^']+)')\s*(?:#.*)?$/m)?.slice(1).find(Boolean);
}

export function lockedWorkspaceVersions(cargoLock) {
  const found = {};
  for (const match of stripBom(cargoLock).matchAll(
    /\[\[package\]\]\r?\nname = "(spotless-[^"]+)"\r?\nversion = "([^"]+)"/g,
  )) {
    found[`Cargo.lock:${match[1]}`] = match[2];
  }
  return found;
}

export function collectProblems(versions, expectedCrates = []) {
  const problems = [];
  for (const crate of expectedCrates) {
    if (!(`Cargo.lock:${crate}` in versions)) {
      problems.push(`Cargo.lock has no entry for ${crate}`);
    }
  }
  const entries = Object.entries(versions);
  for (const [source, value] of entries) {
    if (!isSemver(value)) {
      problems.push(`${source}: not a semantic version (${JSON.stringify(value)})`);
    }
  }
  if (new Set(entries.map(([, value]) => value)).size > 1) {
    problems.push(`versions differ: ${JSON.stringify(versions)}`);
  }
  return problems;
}
