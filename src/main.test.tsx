// SPDX-License-Identifier: GPL-3.0-or-later
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { screen } from "@testing-library/react";

vi.mock("./ipc/player", () => ({
  listenToPlayer: vi.fn(async () => () => {}),
  player: { snapshot: vi.fn(async () => ({ state: null, queue: null, position: null })) },
  library: { tracks: vi.fn(async () => []) },
}));

const indexHtml = readFileSync(resolve(process.cwd(), "index.html"), "utf8");
const bodyMarkup = indexHtml.match(/<body>([\s\S]*)<\/body>/)?.[1] ?? "";

describe("entry point", () => {
  beforeEach(() => {
    vi.resetModules();
  });

  it("mounts the app into the root element declared in index.html", async () => {
    document.body.innerHTML = bodyMarkup;
    await import("./main");
    expect(await screen.findByRole("heading", { level: 1, name: "Spotless" })).toBeInTheDocument();
  });

  it("fails loudly when the root element is missing", async () => {
    document.body.innerHTML = "";
    await expect(import("./main")).rejects.toThrow("Root element is missing");
  });
});
