// SPDX-License-Identifier: GPL-3.0-or-later
// node scripts/update-manifest.mjs <setup.exe> [notes.txt]: writes latest.json beside a signed
// setup, for installed copies to find the release (docs/development.md).
import { readFileSync, writeFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import { pathToFileURL } from "node:url";

const DOWNLOADS = "https://github.com/mailorq/spotless/releases/download";
const SETUP = /^Spotless_(\d+\.\d+\.\d+)_x64-setup\.exe$/;

/** The version the signature was made for, as `tauri signer sign --app-version` records it. */
function signedVersion(signature) {
  const text = Buffer.from(signature, "base64").toString("utf8");
  return /^trusted comment:(?:.*\t)?version:([^\t\r\n]+)/m.exec(text)?.[1];
}

export function manifest(setup, signature, published, notes = "") {
  const version = SETUP.exec(setup)?.[1];
  if (version === undefined) throw new Error(`not the setup of a release: ${setup}`);
  const signed = signedVersion(signature);
  if (signed !== version) {
    throw new Error(`the signature is for version ${signed ?? "none"}, the setup is ${version}: sign it with --app-version ${version}`);
  }
  // UTF-16, which Windows PowerShell writes by default, reads as these.
  if (notes.includes("\0") || notes.includes("\uFFFD")) throw new Error("the notes are not UTF-8 text");
  return {
    version,
    // Shown as plain text before the update is installed.
    ...(notes.trim() && { notes: notes.trim() }),
    pub_date: published.toISOString(),
    platforms: {
      "windows-x86_64-nsis": { signature: signature.trim(), url: `${DOWNLOADS}/v${version}/${setup}` },
    },
  };
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  const [setup, notes] = process.argv.slice(2);
  if (setup === undefined) {
    console.error("usage: node scripts/update-manifest.mjs <setup.exe> [notes.txt]");
    process.exit(1);
  }
  const written = manifest(basename(setup), readFileSync(`${setup}.sig`, "utf8"), new Date(), notes && readFileSync(notes, "utf8"));
  const target = join(dirname(setup), "latest.json");
  writeFileSync(target, `${JSON.stringify(written, null, 2)}\n`);
  console.log(target);
}
