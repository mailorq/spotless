import { readFileSync } from "node:fs";

const read = (path) => readFileSync(new URL(`../${path}`, import.meta.url), "utf8");

const cargo = read("Cargo.toml").match(/^\[workspace\.package\][\s\S]*?^version\s*=\s*"([^"]+)"/m)?.[1];
const pkg = JSON.parse(read("package.json")).version;
const tauri = JSON.parse(read("src-tauri/tauri.conf.json")).version;

const versions = { "Cargo.toml": cargo, "package.json": pkg, "tauri.conf.json": tauri };

if (new Set(Object.values(versions)).size !== 1 || !cargo) {
  console.error("Version mismatch:", versions);
  process.exit(1);
}

console.log(cargo);
