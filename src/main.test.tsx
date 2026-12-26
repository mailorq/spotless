// SPDX-License-Identifier: GPL-3.0-or-later
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { act, screen } from "@testing-library/react";
import { settle } from "./test-fixtures";

vi.mock("./ipc/player", () => ({
  MAX_QUEUE: 100_000,
  listenToPlayer: vi.fn(async () => () => {}),
  player: { snapshot: vi.fn(async () => ({ state: null, queue: null, position: null })) },
}));
vi.mock("./ipc/library", () => ({
  MAX_PAGE: 500,
  library: { tracks: vi.fn(async () => []), albums: vi.fn(async () => []), artists: vi.fn(async () => []) },
  listenToLibrary: vi.fn(async () => () => {}),
}));
vi.mock("./ipc/tools", () => ({
  installer: { status: vi.fn(async () => ({ state: "ready", offer: null })) },
  listenToTools: vi.fn(async () => () => {}),
}));
vi.mock("./ipc/import", () => ({
  importer: {},
  listenToImport: vi.fn(async () => () => {}),
}));
vi.mock("./ipc/location", () => ({
  locations: { current: vi.fn(async () => ({ state: "open", path: "D:\\Music", availableBytes: null })) },
}));

const indexHtml = readFileSync(resolve(process.cwd(), "index.html"), "utf8");
const bodyMarkup = indexHtml.match(/<body>([\s\S]*)<\/body>/)?.[1] ?? "";

describe("entry point", () => {
  beforeEach(() => {
    vi.resetModules();
  });

  it("mounts the app into the root element declared in index.html", async () => {
    document.body.innerHTML = bodyMarkup;
    await act(async () => {
      await import("./main");
    });
    await settle();
    expect(screen.getByRole("heading", { level: 1, name: "Spotless" })).toBeInTheDocument();
    // The stylesheet makes room for the edge of the window by this.
    expect(document.documentElement.dataset.frame).toBe("system");
  });

  it("fails loudly when the root element is missing", async () => {
    document.body.innerHTML = "";
    await expect(import("./main")).rejects.toThrow("Root element is missing");
  });
});
