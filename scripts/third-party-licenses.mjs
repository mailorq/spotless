// SPDX-License-Identifier: GPL-3.0-or-later
import { spawnSync } from "node:child_process";
import { readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

// Resolved on use: the test environment gives modules a URL that is not a file URL.
const projectRoot = () => fileURLToPath(new URL("..", import.meta.url));
const LICENSE_FILE = /^(licen[sc]e|copying|unlicense|notice)([-_.].*)?$/i;
const MAX_LICENSE_BYTES = 256 * 1024;

// Crates whose published package carries no license text, with the text from the license file
// of their upstream repository (dropbox/rust-alloc-no-stdlib, rustaudio/sample, wravery/webview2-rs,
// boinkor-net/governor).
const UPSTREAM_TEXTS = {
  "alloc-stdlib": "dropbox-bsd-3-clause.txt",
  dasp_sample: "rustaudio-mit.txt",
  governor: "governor-mit.txt",
  "webview2-com": "webview2-rs-mit.txt",
  "webview2-com-macros": "webview2-rs-mit.txt",
  "webview2-com-sys": "webview2-rs-mit.txt",
};

/**
 * Crates that end up in the binary: everything the application crate reaches through normal
 * dependency edges. Development and build dependencies are not linked into it.
 */
export function shippedCrates(metadata) {
  const packages = new Map(metadata.packages.map((entry) => [entry.id, entry]));
  const nodes = new Map(metadata.resolve.nodes.map((node) => [node.id, node]));
  const seen = new Set([metadata.resolve.root]);
  const pending = [metadata.resolve.root];
  while (pending.length > 0) {
    for (const dependency of nodes.get(pending.pop())?.deps ?? []) {
      const linked = dependency.dep_kinds.some((kind) => kind.kind === null);
      if (linked && !seen.has(dependency.pkg)) {
        seen.add(dependency.pkg);
        pending.push(dependency.pkg);
      }
    }
  }
  seen.delete(metadata.resolve.root);
  return [...seen]
    .map((id) => packages.get(id))
    .filter((entry) => entry.source !== null)
    .map((entry) => ({
      name: entry.name,
      version: entry.version,
      license: entry.license ?? "UNKNOWN",
      repository: entry.repository ?? null,
      directory: dirname(entry.manifest_path),
    }));
}

export function licenseFiles(directory) {
  return readdirSync(directory, { withFileTypes: true })
    .filter((entry) => entry.isFile() && LICENSE_FILE.test(entry.name))
    .map((entry) => join(directory, entry.name))
    .filter((path) => statSync(path).size <= MAX_LICENSE_BYTES)
    .sort();
}

const normalize = (text) => text.replace(/\r\n?/g, "\n").trim();

/** One entry per component, with the text of every license file it ships. */
export function withTexts(components, readText = (path) => readFileSync(path, "utf8")) {
  return components.map((component) => ({
    ...component,
    texts: component.files.map((path) => normalize(readText(path))).filter((text) => text !== ""),
  }));
}

/** Components that share the same license text are listed once under it. */
export function render(components) {
  const byText = new Map();
  const unlicensed = [];
  for (const component of components) {
    if (component.texts.length === 0) {
      unlicensed.push(component);
    }
    for (const text of new Set(component.texts)) {
      byText.set(text, [...(byText.get(text) ?? []), component]);
    }
  }
  const label = (component) => {
    const source = component.repository ? ` - ${component.repository}` : "";
    return `${component.name} ${component.version} (${component.license})${source}`;
  };
  const sort = (list) => [...list].sort((a, b) => label(a).localeCompare(label(b), "en"));
  const sections = [...byText]
    .map(([text, users]) => ({ text, users: sort(users) }))
    .sort((a, b) => label(a.users[0]).localeCompare(label(b.users[0]), "en"))
    .map(({ text, users }) => `${users.map(label).join("\n")}\n\n${text}`);
  const lines = [
    "Third-party software",
    "",
    "Spotless is licensed under GPL-3.0-or-later (see LICENSE). It includes the components",
    "below, each under its own license.",
  ];
  if (unlicensed.length > 0) {
    lines.push("", "Components without a license file in their package:", ...sort(unlicensed).map(label));
  }
  return `${lines.join("\n")}\n\n${sections.join(`\n\n${"-".repeat(72)}\n\n`)}\n`;
}

function run(command, args) {
  const result = spawnSync(command, args, { cwd: projectRoot(), encoding: "utf8", maxBuffer: 256 * 1024 * 1024 });
  if (result.status !== 0) {
    throw new Error(`${command} ${args.join(" ")} failed: ${result.stderr || result.error}`);
  }
  return result.stdout;
}

function rustComponents(target) {
  const triple = target ?? run("rustc", ["--print", "host-tuple"]).trim();
  const metadata = JSON.parse(
    run("cargo", ["metadata", "--format-version", "1", "--locked", "--manifest-path", "src-tauri/Cargo.toml", "--filter-platform", triple]),
  );
  return shippedCrates(metadata).map((crate) => {
    const files = licenseFiles(crate.directory);
    const upstream = UPSTREAM_TEXTS[crate.name];
    if (files.length === 0 && upstream) {
      files.push(join(projectRoot(), "scripts", "license-texts", upstream));
    }
    return { ...crate, files };
  });
}

function npmComponents() {
  const root = projectRoot();
  const checker = join(root, "node_modules", "license-checker-rseidelsohn", "bin", "license-checker-rseidelsohn.js");
  const report = JSON.parse(run(process.execPath, [checker, "--production", "--json", "--start", root]));
  const own = JSON.parse(readFileSync(join(root, "package.json"), "utf8"));
  return Object.entries(report)
    .filter(([key]) => key !== `${own.name}@${own.version}`)
    .map(([key, info]) => {
      const at = key.lastIndexOf("@");
      const directory = info.path;
      return {
        name: key.slice(0, at),
        version: key.slice(at + 1),
        license: Array.isArray(info.licenses) ? info.licenses.join(" AND ") : String(info.licenses),
        repository: info.repository ?? null,
        files: licenseFiles(directory),
      };
    });
}

export function generate(target) {
  const components = withTexts([...rustComponents(target), ...npmComponents()]);
  for (const component of components.filter((entry) => entry.texts.length === 0)) {
    console.warn(`no license text for ${component.name} ${component.version} (${component.license})`);
  }
  return render(components);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const notice = generate(process.argv[2]);
  const output = join(projectRoot(), "THIRD_PARTY_LICENSES");
  writeFileSync(output, notice, "utf8");
  console.log(`wrote ${output} (${notice.length} characters)`);
}
