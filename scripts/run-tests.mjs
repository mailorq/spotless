// SPDX-License-Identifier: GPL-3.0-or-later
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const vitest = fileURLToPath(new URL("../node_modules/vitest/vitest.mjs", import.meta.url));
const directory = mkdtempSync(join(tmpdir(), "spotless-tests-"));
const reportPath = join(directory, "report.json");

try {
  const run = spawnSync(
    process.execPath,
    [vitest, "run", "--reporter=default", "--reporter=json", `--outputFile.json=${reportPath}`, ...process.argv.slice(2)],
    { stdio: "inherit" },
  );
  if (run.status !== 0) {
    process.exit(run.status ?? 1);
  }

  const report = JSON.parse(readFileSync(reportPath, "utf8"));
  const notRun = (report.numPendingTests ?? 0) + (report.numTodoTests ?? 0);
  if (notRun > 0) {
    console.error(`${notRun} tests were skipped or marked todo; every test must run`);
    process.exit(1);
  }
  if ((report.numTotalTests ?? 0) === 0) {
    console.error("No tests were executed");
    process.exit(1);
  }
} finally {
  rmSync(directory, { recursive: true, force: true });
}
