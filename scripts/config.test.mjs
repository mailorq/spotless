// SPDX-License-Identifier: GPL-3.0-or-later
import { readFileSync, readdirSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import viteConfig from "../vite.config.ts";

const read = (path) => readFileSync(resolve(process.cwd(), path), "utf8");
const tauriConfig = JSON.parse(read("src-tauri/tauri.conf.json"));
const capability = JSON.parse(read("src-tauri/capabilities/default.json"));
const packageJson = JSON.parse(read("package.json"));

// The command list in build.rs puts every application command under the capability check.
const manifestCommands = [...(read("src-tauri/build.rs").match(/const COMMANDS[^=]*=\s*&\[([\s\S]*?)\];/)?.[1] ?? "").matchAll(/"([a-z_]+)"/g)].map(
  (match) => match[1],
);
const registeredCommands = [
  ...(read("src-tauri/src/lib.rs").match(/generate_handler!\[([\s\S]*?)\]/)?.[1] ?? "").matchAll(/\b[a-z_]+::([a-z_]+)/g),
].map((match) => match[1]);

// The CSP and the permission list are security decisions: changing them must change this test.
const PRODUCTION_CSP = [
  "default-src 'self'",
  "script-src 'self'",
  "style-src 'self'",
  "img-src 'self' data: cover: http://cover.localhost",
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
  "img-src 'self' data: cover: http://cover.localhost",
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

  it("gets no asset as a data URL, from which the CSP takes no font", () => {
    expect(viteConfig.build.assetsInlineLimit).toBe(0);
  });

  it("allows no security overrides", () => {
    expect(Object.keys(tauriConfig.app.security).sort()).toEqual(["csp", "devCsp", "freezePrototype"]);
    expect(tauriConfig.app.security.freezePrototype).toBe(true);
    expect(tauriConfig.app.withGlobalTauri).toBeUndefined();
  });

  it("asks only the releases of the project for updates, and requires their signature", () => {
    const releases = /^const RELEASES: &str = "([^"]+)";/m.exec(read("src-tauri/src/updates.rs"))[1];
    expect(Object.keys(tauriConfig.plugins)).toEqual(["updater"]);
    expect(tauriConfig.plugins.updater).toEqual({
      pubkey: expect.any(String),
      endpoints: [`${releases}/latest/download/latest.json`],
      requireSignedVersion: true,
      windows: { installMode: "passive" },
    });
  });

  it("carries the public key that installed copies check an update with", () => {
    // Without one they only open the page of the release.
    const box = Buffer.from(tauriConfig.plugins.updater.pubkey, "base64").toString("utf8");
    expect(box).toMatch(/^untrusted comment: minisign public key: [0-9A-F]+\nRW[A-Za-z0-9+/]{54}\n$/);
  });

  it("defines a single main window", () => {
    expect(tauriConfig.app.windows.map((window) => window.label)).toEqual(["main"]);
    expect(tauriConfig.app.windows.some((window) => window.url !== undefined)).toBe(false);
  });

  it("creates the main window in code and closes the web view capabilities outside the ACL", () => {
    const [window] = tauriConfig.app.windows;
    // The window is built in src-tauri/src/lib.rs, where permission prompts and downloads are denied.
    expect(window.create).toBe(false);
    expect(window.dragDropEnabled).toBe(false);
    expect(window.zoomHotkeysEnabled).toBe(true);
    const source = read("src-tauri/src/lib.rs");
    expect(source).toMatch(/on_permission_request\(\|_, _\| PermissionResponse::Deny\)/);
    expect(source).toMatch(/on_download\(\|_, _\| false\)/);
  });

  it("keeps the library out of the roaming profile", () => {
    const source = read("src-tauri/src/lib.rs");
    expect(source).toMatch(/app\s*\.path\(\)\s*\.app_local_data_dir\(\)/);
    expect(source).not.toMatch(/app_data_dir\(\)/);
  });

  it("leaves the top of the window to the page on Windows only", () => {
    const source = read("src-tauri/src/lib.rs");
    expect(source).toMatch(/#\[cfg\(windows\)\]\s*let window = window\.decorations\(false\);/);
    expect(source.match(/\.decorations\(/g)).toHaveLength(1);
    expect(tauriConfig.app.windows[0].decorations).toBeUndefined();
  });

  it("grants the commands of the window by name, each to the platform that needs them", () => {
    const granted = (name) => {
      const { platforms, windows, permissions, webviews, remote } = JSON.parse(read(`src-tauri/capabilities/${name}.json`));
      expect({ windows, webviews, remote }).toEqual({ windows: ["main"], webviews: undefined, remote: undefined });
      return { platforms, permissions };
    };
    expect(granted("windows")).toEqual({
      platforms: ["windows"],
      permissions: [
        "core:window:allow-start-dragging",
        "core:window:allow-internal-toggle-maximize",
        "core:window:allow-minimize",
        "core:window:allow-toggle-maximize",
        "core:window:allow-close",
        "core:window:allow-is-maximized",
      ],
    });
    expect(granted("macos")).toEqual({
      platforms: ["macOS"],
      permissions: ["core:window:allow-start-dragging", "core:window:allow-internal-toggle-maximize"],
    });
  });

  it("grants only the reviewed permissions to the main window on every platform", () => {
    const files = readdirSync(resolve(process.cwd(), "src-tauri/capabilities")).sort();
    expect(files).toEqual(["default.json", "macos.json", "windows.json"]);
    expect(capability.platforms).toBeUndefined();
    expect(capability.windows).toEqual(["main"]);
    expect(capability.webviews).toBeUndefined();
    expect(capability.remote).toBeUndefined();
    expect(capability.permissions).toEqual([
      "core:event:allow-listen",
      "core:event:allow-unlisten",
      "core:webview:allow-set-webview-zoom",
      ...manifestCommands.map((command) => `allow-${command.replaceAll("_", "-")}`),
    ]);
  });

  it("checks every registered command against the capability", () => {
    expect(manifestCommands.length).toBeGreaterThan(0);
    expect([...registeredCommands].sort()).toEqual([...manifestCommands].sort());
  });

  it("runs every library command off the main thread", () => {
    const commands = read("src-tauri/src/commands.rs");
    // Without `async` a command runs on the main thread and holds the window while it reads.
    const library = [...commands.matchAll(/(#\[tauri::command[^\]]*\])\s*pub fn ((?:library|playlist)_[a-z_]+)/g)];
    expect(library.length).toBeGreaterThanOrEqual(19);
    for (const [, attribute, name] of library) {
      expect(attribute, name).toBe("#[tauri::command(async)]");
    }
  });

  it("points the development server at the loopback address", () => {
    expect(tauriConfig.build.devUrl).toBe("http://127.0.0.1:1420");
  });
});

describe("Windows installer", () => {
  const hooks = read("src-tauri/windows/hooks.nsh");
  const [before, after] = ["NSIS_HOOK_PREUNINSTALL", "NSIS_HOOK_POSTUNINSTALL"].map(
    (name) => new RegExp(`^!macro ${name}\\n([\\s\\S]*?)^!macroend`, "m").exec(hooks)?.[1] ?? "",
  );
  const wiped = [...hooks.matchAll(/^\s*!insertmacro DeleteOwnFolder "([^"]*)"/gm)].map((match) => match[1]);

  it("installs for the current user, with the hooks and the texts of this project", () => {
    expect(tauriConfig.bundle.windows).toEqual({
      nsis: {
        installMode: "currentUser",
        installerHooks: "windows/hooks.nsh",
        customLanguageFiles: { English: "windows/English.nsh" },
      },
    });
  });

  it("is checked against the template of this version of the Tauri CLI", () => {
    // The hooks and the texts depend on it: read docs/decisions/windows-installer.md before changing the number.
    expect(packageJson.devDependencies["@tauri-apps/cli"]).toBe("2.12.3");
  });

  it("clears the box before the template deletes the whole data folder", () => {
    expect(before.trim().split("\n").at(-1)?.trim()).toBe("StrCpy $DeleteAppDataCheckboxState 0");
    expect(after).toMatch(/^\s*\$\{If\} \$DeleteAppFiles = 1\n/);
  });

  it("deletes every folder of the application by name and never the library", () => {
    const sources = ["crates/app/src/location.rs", "crates/app/src/tools.rs", "src-tauri/src/updates.rs"].map((path) => read(path).split("#[cfg(test)]")[0]).join("\n");
    const folders = [...sources.matchAll(/\bdata\.join\("([^"]+)"\)/g)].map((match) => match[1]);
    expect(folders).toContain("library");
    const own = folders.filter((name) => name !== "library");
    expect(wiped.sort()).toEqual([...own, "tools.new", "tools.old", "logs", "EBWebView"].sort());
    expect(hooks).not.toMatch(/\$APPDATA|\blibrary"/);
  });

  it("deletes the files that keep the listening state", () => {
    const names = [...read("crates/app/src/listening.rs").matchAll(/^const \w+_FILE: &str = "([^"]+)";/gm)].map((match) => match[1]);
    expect(names).toHaveLength(2);
    for (const name of names.flatMap((file) => [file, `${file}.new`])) {
      expect(hooks).toContain(`Delete "$LOCALAPPDATA\\\${BUNDLEID}\\${name}"`);
    }
    const lock = /^const LOCK: &str = "([^"]+)";/m.exec(read("crates/app/src/listening.rs"))[1];
    expect(hooks).toContain(`Delete "$LOCALAPPDATA\\\${BUNDLEID}\\${lock}"`);
    const running = /^\s*const RUNNING: &str = "([^"]+)";/m.exec(read("src-tauri/src/updates.rs"))[1];
    expect(hooks).toContain(`Delete "$LOCALAPPDATA\\\${BUNDLEID}\\${running}"`);
  });

  it("deletes nothing behind a link", () => {
    // RMDir /r of NSIS empties the target of a junction, rmdir of Windows removes the junction.
    expect(hooks).not.toMatch(/^\s*RMDir \/r/im);
    const rmdir = String.raw`rmdir /s /q "$LOCALAPPDATA\${BUNDLEID}\${NAME}"`;
    expect(hooks).toContain(rmdir);
    expect(after).toMatch(/"REPARSE_POINT" \$R0\n\s*\$\{If\} \$R0 <> 1\n\s*RMDir "\$LOCALAPPDATA\\\$\{BUNDLEID\}"\n/);
  });

  it("says next to the box that the library stays", () => {
    expect(read("src-tauri/windows/English.nsh")).toMatch(/^LangString deleteAppData \$\{LANG_ENGLISH\} "[^"]*Your library stays\."$/m);
  });
});

describe("application crate", () => {
  it("builds no library form that only mobile targets load", () => {
    expect(read("src-tauri/Cargo.toml")).not.toMatch(/^crate-type/m);
  });
});

describe("CI workflow", () => {
  const workflow = read(".github/workflows/ci.yml");
  const jobsSection = workflow.slice(workflow.indexOf("\njobs:\n") + "\njobs:\n".length);
  const jobs = Object.fromEntries(
    jobsSection
      .split(/^(?= {2}[a-z-]+:\n)/m)
      .map((block) => [/^ {2}([a-z-]+):/.exec(block)?.[1] ?? "", block])
      .filter(([name]) => name !== ""),
  );

  it("defines the expected jobs", () => {
    expect(Object.keys(jobs).sort()).toEqual(["checks", "deny", "package", "publish", "release"]);
  });

  it("builds the debug profile small enough for the disk of a hosted runner", () => {
    expect(jobs.checks).toMatch(/^ {4}env:\n(?: {6}#.*\n)* {6}CARGO_PROFILE_DEV_DEBUG: line-tables-only$/m);
  });

  it("pins every action to a full commit SHA", () => {
    const uses = [...workflow.matchAll(/^\s*- uses: (\S+)/gm)].map((match) => match[1]);
    expect(uses.length).toBeGreaterThan(0);
    for (const reference of uses) {
      expect(reference, reference).toMatch(/@[0-9a-f]{40}$/);
    }
  });

  it("gives write access to the release only to the jobs that run no build code", () => {
    expect(workflow).toMatch(/^permissions:\n {2}contents: read$/m);
    const writers = Object.entries(jobs)
      .filter(([, body]) => body.includes("contents: write"))
      .map(([name]) => name)
      .sort();
    expect(writers).toEqual(["publish", "release"]);
  });

  it("holds no secret besides the token that GitHub gives every run", () => {
    // Updates are signed by hand, so their key never reaches GitHub.
    const used = [...workflow.matchAll(/secrets\.(\w+)/g)].map((match) => match[1]);
    expect([...new Set(used)]).toEqual(["GITHUB_TOKEN"]);
    expect(workflow).not.toMatch(/TAURI_SIGNING|createUpdaterArtifacts|secrets:\s*inherit/);
  });

  it("prints the checksums in the log, which a later change of the draft does not reach", () => {
    expect(jobs.publish).toMatch(/sha256sum -- \* > SHA256SUMS\.txt\)\n {10}cat flat\/SHA256SUMS\.txt\n/);
  });

  it("drafts a full release, the only kind that installed copies find", () => {
    expect(jobs.release).toContain("-F draft=true -F prerelease=false");
  });

  it("builds the packages without secrets and without a build action holding a token", () => {
    expect(jobs.package).not.toMatch(/\$\{\{\s*secrets\./);
    expect(jobs.package).not.toMatch(/tauri-action/);
    expect(jobs.package).toMatch(/permissions:\n {6}contents: read/);
    expect(jobs.package).toMatch(/run: npm run tauri build/);
  });

  it("writes the notice before it builds with the release configuration", () => {
    for (const name of ["checks", "package"]) {
      const body = jobs[name];
      const notice = body.search(/third-party-licenses\.mjs|npm run notice/);
      const build = body.search(/tauri build[^\n]*--config src-tauri\/tauri\.release\.conf\.json/);
      expect(notice, name).toBeGreaterThan(-1);
      expect(build, name).toBeGreaterThan(notice);
    }
  });

  it("never writes to a release from a job that checks out and builds", () => {
    for (const name of ["checks", "deny", "package"]) {
      expect(jobs[name], name).not.toMatch(/GH_TOKEN|GITHUB_TOKEN/);
    }
  });
});

describe("license metadata", () => {
  const workspaceLicense = read("Cargo.toml").match(/\[workspace\.package\][\s\S]*?^license\s*=\s*"([^"]+)"/m)?.[1];

  it("agrees across Cargo.toml, package.json and tauri.conf.json", () => {
    expect(workspaceLicense).toBe("GPL-3.0-or-later");
    expect(packageJson.license).toBe(workspaceLicense);
    expect(tauriConfig.bundle.license).toBe(workspaceLicense);
  });

  it("ships the license, the disclaimer and the picture of the media overlay with the bundle", () => {
    expect(tauriConfig.bundle.licenseFile).toBe("../LICENSE");
    expect(tauriConfig.bundle.resources).toEqual({
      "icons/128x128@2x.png": "icon.png",
      "../LICENSE": "LICENSE",
      "../DISCLAIMER.md": "DISCLAIMER.md",
    });
  });

  it("adds the generated third-party notice only through the release configuration", () => {
    // A resource that does not exist fails every cargo build, and the notice is generated, not committed.
    expect(read(".gitignore")).toMatch(/^\/THIRD_PARTY_LICENSES$/m);
    expect(JSON.parse(read("src-tauri/tauri.release.conf.json"))).toEqual({
      bundle: { resources: { "../THIRD_PARTY_LICENSES": "THIRD_PARTY_LICENSES" } },
    });
    expect(packageJson.scripts.package).toBe("npm run notice && tauri build --config src-tauri/tauri.release.conf.json");
    expect(packageJson.scripts.notice).toBe("node scripts/third-party-licenses.mjs");
  });
});
