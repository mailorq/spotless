// SPDX-License-Identifier: GPL-3.0-or-later
import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { findViolations } from "./licenses.mjs";

const checkerBin = fileURLToPath(new URL("../node_modules/license-checker-rseidelsohn/bin/license-checker-rseidelsohn.js", import.meta.url));

const projectRoot = fileURLToPath(new URL("..", import.meta.url));

const run = spawnSync(process.execPath, [checkerBin, "--production", "--json", "--start", projectRoot], {
  cwd: projectRoot,
  encoding: "utf8",
  maxBuffer: 64 * 1024 * 1024,
});

if (run.status !== 0) {
  console.error(run.stderr || "license-checker failed");
  process.exit(1);
}

const rootPackage = JSON.parse(readFileSync(new URL("../package.json", import.meta.url), "utf8"));
const report = JSON.parse(run.stdout);
delete report[`${rootPackage.name}@${rootPackage.version}`];
const violations = findViolations(report);

if (Object.keys(report).length === 0) {
  console.error("license-checker returned no packages");
  process.exit(1);
}

if (violations.length > 0) {
  console.error("Production dependencies with licenses outside the allow list:");
  for (const violation of violations) {
    console.error(`  ${violation}`);
  }
  process.exit(1);
}

console.log(`${Object.keys(report).length} production packages passed the license check`);
