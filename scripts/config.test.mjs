// SPDX-License-Identifier: GPL-3.0-or-later
import { readFileSync, readdirSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";

const read = (path) => readFileSync(resolve(process.cwd(), path), "utf8");
const tauriConfig = JSON.parse(read("src-tauri/tauri.conf.json"));
const capability = JSON.parse(read("src-tauri/capabilities/default.json"));
const packageJson = JSON.parse(read("package.json"));

// The command list in build.rs puts every application command under the capability check.
const manifestCommands = [...(read("src-tauri/build.rs").match(/const COMMANDS[^=]*=\s*&\[([\s\S]*?)\];/)?.[1] ?? "").matchAll(/"([a-z_]+)"/g)].map(
  (match) => match[1],
);
const registeredCommands = [
  ...(read("src-tauri/src/lib.rs").match(/generate_handler!\[([\s\S]*?)\]/)?.[1] ?? "").matchAll(/commands::([a-z_]+)/g),
].map((match) => match[1]);

// Any change to these values is a security decision and must update this test together with the review.
const PRODUCTION_CSP = [
  "default-src 'self'",
  "script-src 'self'",
  "style-src 'self'",
  "img-src 'self' data:",
  "connect-src 'self' ipc: http://ipc.localhost",
  "base-uri 'none'",
  "form-action 'none'",
  "object-src 'none'",
  "frame-src 'none'",
].join("; ");

const DEVELOPMENT_CSP = [
  "default-src 'self'",
  "script-src 'self'",
  "style-src 'self' 'unsafe-inline'",
  "img-src 'self' data:",
  "connect-src 'self' ipc: http://ipc.localhost ws://127.0.0.1:1420",
  "base-uri 'none'",
  "form-action 'none'",
  "object-src 'none'",
  "frame-src 'none'",
].join("; ");

describe("Tauri security configuration", () => {
  it("pins the production and development CSP exactly", () => {
    expect(tauriConfig.app.security.csp).toBe(PRODUCTION_CSP);
    expect(tauriConfig.app.security.devCsp).toBe(DEVELOPMENT_CSP);
  });

  it("allows no security overrides", () => {
    expect(Object.keys(tauriConfig.app.security).sort()).toEqual(["csp", "devCsp", "freezePrototype"]);
    expect(tauriConfig.app.security.freezePrototype).toBe(true);
    expect(tauriConfig.app.withGlobalTauri).toBeUndefined();
    expect(tauriConfig.plugins ?? {}).toEqual({});
  });

  it("defines a single main window", () => {
    expect(tauriConfig.app.windows.map((window) => window.label)).toEqual(["main"]);
    expect(tauriConfig.app.windows.some((window) => window.url !== undefined)).toBe(false);
  });

  it("grants only the reviewed permissions to the main window from one capability file", () => {
    expect(readdirSync(resolve(process.cwd(), "src-tauri/capabilities"))).toEqual(["default.json"]);
    expect(capability.windows).toEqual(["main"]);
    expect(capability.webviews).toBeUndefined();
    expect(capability.remote).toBeUndefined();
    expect(capability.permissions).toEqual([
      "core:event:allow-listen",
      "core:event:allow-unlisten",
      ...manifestCommands.map((command) => `allow-${command.replaceAll("_", "-")}`),
    ]);
  });

  it("checks every registered command against the capability", () => {
    expect(manifestCommands.length).toBeGreaterThan(0);
    expect([...registeredCommands].sort()).toEqual([...manifestCommands].sort());
  });

  it("points the development server at the loopback address", () => {
    expect(tauriConfig.build.devUrl).toBe("http://127.0.0.1:1420");
  });
});

describe("license metadata", () => {
  const workspaceLicense = read("Cargo.toml").match(/\[workspace\.package\][\s\S]*?^license\s*=\s*"([^"]+)"/m)?.[1];

  it("agrees across Cargo.toml, package.json and tauri.conf.json", () => {
    expect(workspaceLicense).toBe("GPL-3.0-or-later");
    expect(packageJson.license).toBe(workspaceLicense);
    expect(tauriConfig.bundle.license).toBe(workspaceLicense);
  });

  it("ships the license and the disclaimer with the bundle", () => {
    expect(tauriConfig.bundle.licenseFile).toBe("../LICENSE");
    expect(tauriConfig.bundle.resources).toEqual({ "../LICENSE": "LICENSE", "../DISCLAIMER.md": "DISCLAIMER.md" });
  });
});
