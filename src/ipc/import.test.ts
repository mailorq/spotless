// SPDX-License-Identifier: GPL-3.0-or-later
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { type ImportFinished, importer, listenToImport } from "./import";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));

const invokeMock = vi.mocked(invoke);

describe("import commands", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockResolvedValue(null);
  });

  it("refers to folders by id and sends the choices made for the import", async () => {
    await importer.chooseFolder();
    await importer.scan(3);
    await importer.start(3, "mp3", true);
    await importer.cancel();
    expect(invokeMock.mock.calls).toEqual([
      ["import_choose_folder", undefined],
      ["import_scan", { folder: 3 }],
      ["import_start", { folder: 3, storage: "mp3", playlist: true }],
      ["import_cancel", undefined],
    ]);
  });

  it("returns null when the folder dialog was closed", async () => {
    await expect(importer.chooseFolder()).resolves.toBeNull();
  });

  it("passes the import error codes through", async () => {
    for (const code of ["importUnavailable", "importRunning", "folderUnavailable", "scanCancelled"]) {
      invokeMock.mockRejectedValueOnce(code);
      await expect(importer.scan(1)).rejects.toBe(code);
    }
  });
});

describe("import events", () => {
  it("routes progress and the report to their listeners", async () => {
    const handlers = new Map<string, (event: { payload: unknown }) => void>();
    vi.mocked(listen).mockImplementation(async (name, handler) => {
      handlers.set(name, handler as (event: { payload: unknown }) => void);
      return () => {};
    });
    const onProgress = vi.fn();
    const onFinished = vi.fn();
    await listenToImport({ onProgress, onFinished });
    const progress = { total: 2, done: 1, imported: 1, duplicates: 0, refused: 0, failed: 0, updated: 0 };
    const report: ImportFinished = { progress, refused: [], failed: [], converted: [], stopped: "cancelled", playlist: { state: "skipped" } };
    handlers.get("import://progress")?.({ payload: progress });
    handlers.get("import://finished")?.({ payload: report });
    expect(onProgress).toHaveBeenCalledWith(progress);
    expect(onFinished).toHaveBeenCalledWith(report);
  });
});
