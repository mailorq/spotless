// SPDX-License-Identifier: GPL-3.0-or-later
import { type ImportFinished, importer, type ScanPreview } from "../ipc/import";
import { storedStorage, useImportStore } from "./import";

vi.mock("../ipc/import", () => ({
  importer: { chooseFolder: vi.fn(), scan: vi.fn(), start: vi.fn(), cancel: vi.fn() },
  listenToImport: vi.fn(),
}));

const preview: ScanPreview = {
  audioFiles: 3,
  audioBytes: 3_000_000,
  formats: [{ container: "flac", files: 3 }],
  notAudio: 1,
  links: 0,
  tooLarge: 0,
  notFiles: 0,
  unreadable: [],
  truncated: false,
};
const folder = { id: 7, name: "Music" };
const progress = { total: 3, done: 1, imported: 1, duplicates: 0, refused: 0, failed: 0, updated: 0 };
const report: ImportFinished = { progress: { ...progress, done: 3, imported: 3 }, refused: [], failed: [], converted: [], stopped: null, playlist: null };

const state = () => useImportStore.getState();

describe("import flow", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    localStorage.clear();
    useImportStore.setState({
      visible: true,
      phase: { step: "intro" },
      storage: "original",
      playlist: false,
      defaultStorage: "original",
      error: null,
    });
    vi.mocked(importer.chooseFolder).mockResolvedValue(folder);
    vi.mocked(importer.scan).mockResolvedValue(preview);
    vi.mocked(importer.start).mockResolvedValue(null);
    vi.mocked(importer.cancel).mockResolvedValue(null);
  });

  it("scans the chosen folder and shows what it holds", async () => {
    await state().choose();
    expect(importer.scan).toHaveBeenCalledWith(7);
    expect(state().phase).toEqual({ step: "preview", folder, preview });
  });

  it("goes back when the folder dialog is closed", async () => {
    vi.mocked(importer.chooseFolder).mockResolvedValue(null);
    await state().choose();
    expect(state().phase.step).toBe("intro");
    expect(importer.scan).not.toHaveBeenCalled();
    expect(state().error).toBeNull();
  });

  it("stops a scan without calling it an error", async () => {
    vi.mocked(importer.scan).mockImplementation(async () => {
      state().stopScan();
      throw "scanCancelled";
    });
    await state().choose();
    expect(importer.cancel).toHaveBeenCalledOnce();
    expect(state().phase.step).toBe("intro");
    expect(state().error).toBeNull();
  });

  it("cancels the scan when the dialog is closed during it", async () => {
    let finish: () => void = () => {};
    vi.mocked(importer.scan).mockImplementation(
      () => new Promise((_, reject) => (finish = () => reject("scanCancelled"))),
    );
    const choosing = state().choose();
    await Promise.resolve();
    await Promise.resolve();
    expect(state().phase.step).toBe("scanning");
    state().hide();
    expect(importer.cancel).toHaveBeenCalledOnce();
    expect(state().visible).toBe(false);
    finish();
    await choosing;
    expect(state().phase.step).toBe("intro");
  });

  it("reports the errors of choosing and scanning", async () => {
    for (const code of ["folderUnavailable", "importRunning", "invalidInput"]) {
      vi.mocked(importer.scan).mockRejectedValueOnce(code);
      await state().choose();
      expect(state().error).toBe(code);
      expect(state().phase.step).toBe("intro");
    }
    vi.mocked(importer.chooseFolder).mockRejectedValueOnce("folderUnavailable");
    await state().choose();
    expect(state().error).toBe("folderUnavailable");
  });

  it("starts with the chosen storage mode and follows the progress to the report", async () => {
    await state().choose();
    state().setStorage("mp3");
    await state().start();
    expect(importer.start).toHaveBeenCalledWith(7, "mp3", false);
    expect(state().phase).toMatchObject({ step: "importing", folder, progress: { total: 3, done: 0 } });
    state().onProgress(progress);
    expect(state().phase).toMatchObject({ step: "importing", progress });
    state().onFinished(report);
    // The report keeps what the scan skipped.
    expect(state().phase).toEqual({ step: "finished", folder, preview, report });
  });

  it("keeps the report when it arrives before the start command returns", async () => {
    await state().choose();
    vi.mocked(importer.start).mockImplementation(async () => {
      state().onProgress(progress);
      state().onFinished(report);
      return null;
    });
    await state().start();
    expect(state().phase.step).toBe("finished");
  });

  it("stays on the preview with the reason when the import cannot start", async () => {
    await state().choose();
    for (const code of ["importUnavailable", "importRunning", "invalidInput", "libraryLocked"]) {
      vi.mocked(importer.start).mockRejectedValueOnce(code);
      await state().start();
      expect(state().phase.step).toBe("preview");
      expect(state().error).toBe(code);
    }
  });

  it("stops the import once and waits for the report", async () => {
    await state().choose();
    await state().start();
    state().stop();
    state().stop();
    expect(importer.cancel).toHaveBeenCalledOnce();
    expect(state().phase).toMatchObject({ step: "importing", stopping: true });
    state().onFinished({ ...report, stopped: "cancelled" });
    expect(state().phase).toMatchObject({ step: "finished", report: { stopped: "cancelled" } });
  });

  it("follows an import it did not start, such as one that runs since before a reload", () => {
    state().onProgress(progress);
    expect(state().phase).toEqual({ step: "importing", folder: null, preview: null, progress, stopping: false });
  });

  it("keeps an import running while hidden and drops the report once it is closed", async () => {
    await state().choose();
    await state().start();
    state().hide();
    expect(state().phase.step).toBe("importing");
    state().onFinished(report);
    state().show();
    expect(state().phase.step).toBe("finished");
    state().hide();
    expect(state().phase.step).toBe("intro");
  });

  it("stops a scan or import of another window after importRunning", () => {
    useImportStore.setState({ error: "importRunning" });
    state().stopOther();
    expect(importer.cancel).toHaveBeenCalledOnce();
    expect(state().error).toBeNull();
  });

  it("starts every import with the default format and keeps it for the next start", async () => {
    state().setDefaultStorage("mp3");
    expect(localStorage.getItem("spotless.storage")).toBe("mp3");
    expect(storedStorage()).toBe("mp3");
    state().hide();
    state().show();
    expect(state().storage).toBe("mp3");

    // The choice of the import on the screen stays while the dialog is hidden.
    await state().choose();
    state().setStorage("original");
    state().hide();
    state().show();
    expect(state().storage).toBe("original");
    expect(state().defaultStorage).toBe("mp3");

    await state().start();
    state().onFinished(report);
    state().hide();
    state().show();
    expect(state().storage).toBe("mp3");
  });

  it("starts the next import after a finished one from the default format", async () => {
    await state().choose();
    state().setStorage("mp3");
    await state().start();
    state().onFinished(report);
    await state().choose();
    expect(state().storage).toBe("original");

    // A folder chosen anew from the preview keeps the choice made there.
    state().setStorage("mp3");
    await state().choose();
    expect(state().storage).toBe("mp3");
  });

  it("asks for a playlist only for the folder it was chosen for", async () => {
    await state().choose();
    expect(state().playlist).toBe(false);
    state().setPlaylist(true);
    // The choice stays while the dialog is hidden and after a start that failed.
    state().hide();
    state().show();
    vi.mocked(importer.start).mockRejectedValueOnce("importRunning");
    await state().start();
    await state().start();
    expect(vi.mocked(importer.start).mock.calls).toEqual([
      [7, "original", true],
      [7, "original", true],
    ]);
    state().onFinished(report);
    await state().choose();
    expect(state().playlist).toBe(false);

    state().setPlaylist(true);
    await state().choose();
    await state().start();
    expect(importer.start).toHaveBeenLastCalledWith(7, "original", false);
  });

  it("falls back to the original for an unknown stored format and works without storage", () => {
    localStorage.setItem("spotless.storage", "flac");
    expect(storedStorage()).toBe("original");
    const failing = vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new Error("denied");
    });
    state().setDefaultStorage("mp3");
    expect(state().defaultStorage).toBe("mp3");
    failing.mockRestore();
    const reading = vi.spyOn(Storage.prototype, "getItem").mockImplementation(() => {
      throw new Error("denied");
    });
    expect(storedStorage()).toBe("original");
    reading.mockRestore();
  });
});
