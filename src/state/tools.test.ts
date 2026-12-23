// SPDX-License-Identifier: GPL-3.0-or-later
import { importer } from "../ipc/import";
import { installer, listenToTools, type ToolsOffer, type ToolsStatus } from "../ipc/tools";
import { useImportStore } from "./import";
import { chooseFolder, connectTools, offerTools, openImport, useToolsStore } from "./tools";

vi.mock("../ipc/tools", () => ({
  installer: { status: vi.fn(), download: vi.fn(), pickArchive: vi.fn(), cancel: vi.fn() },
  listenToTools: vi.fn(),
}));

vi.mock("../ipc/import", async (original) => ({
  ...(await original<typeof import("../ipc/import")>()),
  importer: { chooseFolder: vi.fn() },
}));

const offer: ToolsOffer = {
  source: "github.com/FFmpeg-Builds/FFmpeg-Builds",
  url: "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/a/ffmpeg.zip",
  downloadBytes: 1000,
  installedBytes: 2000,
  license: "LGPL-3.0-or-later",
};
const missing: ToolsStatus = { state: "missing", offer };

const state = () => useToolsStore.getState();

/** A command that answers when the test says so. */
function pending<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((done, fail) => {
    resolve = done;
    reject = fail;
  });
  return { promise, resolve, reject };
}

describe("ffmpeg state", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    localStorage.clear();
    useToolsStore.setState({
      state: "missing",
      offer,
      visible: false,
      phase: { step: "offer" },
      stopping: false,
      error: null,
    });
    useImportStore.setState({ visible: false, phase: { step: "intro" }, error: null });
    vi.mocked(installer.status).mockResolvedValue(missing);
    vi.mocked(installer.cancel).mockResolvedValue(null);
  });

  it("opens the offer at the start only while the tools are missing and it was not dismissed", async () => {
    await state().check();
    expect(state().visible).toBe(true);

    for (const status of [{ state: "ready", offer }, { state: "unsupported", offer: null }] as const) {
      useToolsStore.setState({ visible: false });
      vi.mocked(installer.status).mockResolvedValue(status);
      await state().check();
      expect(state().state).toBe(status.state);
      expect(state().visible).toBe(false);
    }

    localStorage.setItem("spotless.toolsOffer", "dismissed");
    vi.mocked(installer.status).mockResolvedValue(missing);
    await state().check();
    expect(state().state).toBe("missing");
    expect(state().visible).toBe(false);
  });

  it("asks for the status when it connects and follows the progress", async () => {
    const stop = vi.fn();
    vi.mocked(listenToTools).mockResolvedValue(stop);
    await expect(connectTools()).resolves.toBe(stop);
    expect(installer.status).toHaveBeenCalledOnce();
    expect(listenToTools).toHaveBeenCalledWith({ onProgress: state().onProgress });
  });

  it("does not put the offer over an open import", async () => {
    useImportStore.setState({ visible: true });
    await state().check();
    expect(state().visible).toBe(false);
  });

  it("keeps what it knows when the status cannot be read", async () => {
    useToolsStore.setState({ state: "unknown", offer: null });
    vi.mocked(installer.status).mockRejectedValue("playerUnavailable");
    await state().check();
    expect(state().state).toBe("unknown");
    openImport();
    expect(useImportStore.getState().visible).toBe(true);
    expect(state().visible).toBe(false);
  });

  it("drops a status answer that an installation has overtaken", async () => {
    const status = pending<ToolsStatus>();
    vi.mocked(installer.status).mockReturnValue(status.promise);
    const checking = state().check();
    vi.mocked(installer.download).mockResolvedValue(null);
    await state().download();
    status.resolve(missing);
    await checking;
    expect(state().state).toBe("ready");
    expect(state().phase.step).toBe("done");
  });

  it("leads the import to the offer only while the tools can be installed", () => {
    openImport();
    expect(state().visible).toBe(true);
    expect(useImportStore.getState().visible).toBe(false);

    for (const tools of ["ready", "unsupported"] as const) {
      useToolsStore.setState({ state: tools, visible: false });
      useImportStore.setState({ visible: false });
      openImport();
      expect(state().visible).toBe(false);
      expect(useImportStore.getState().visible).toBe(true);
    }
  });

  it("opens the import instead of the offer when the tools are back", async () => {
    const status = pending<ToolsStatus>();
    vi.mocked(installer.status).mockReturnValue(status.promise);
    openImport();
    expect(state().visible).toBe(true);
    status.resolve({ state: "ready", offer });
    await vi.waitFor(() => expect(useImportStore.getState().visible).toBe(true));
    expect(state().visible).toBe(false);
  });

  it("leaves the offer alone when it was closed or used while the tools were looked for", async () => {
    const closed = pending<ToolsStatus>();
    vi.mocked(installer.status).mockReturnValueOnce(closed.promise);
    openImport();
    state().hide();
    closed.resolve({ state: "ready", offer });
    await vi.waitFor(() => expect(state().state).toBe("ready"));
    expect(useImportStore.getState().visible).toBe(false);

    useToolsStore.setState({ state: "missing" });
    const late = pending<ToolsStatus>();
    vi.mocked(installer.status).mockReturnValueOnce(late.promise);
    vi.mocked(installer.download).mockReturnValue(new Promise(() => {}));
    openImport();
    void state().download();
    late.resolve({ state: "ready", offer });
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(state().phase.step).toBe("downloading");
    expect(useImportStore.getState().visible).toBe(false);

    // The answer would come only after the installation.
    vi.mocked(installer.status).mockClear();
    openImport();
    expect(installer.status).not.toHaveBeenCalled();
  });

  it("offers the tools after a command missed them, also when they went away since the last look", async () => {
    localStorage.setItem("spotless.toolsOffer", "dismissed");
    await expect(offerTools()).resolves.toBe(true);
    expect(installer.status).not.toHaveBeenCalled();
    expect(state().visible).toBe(true);

    useToolsStore.setState({ state: "ready", visible: false, phase: { step: "done" } });
    await expect(offerTools()).resolves.toBe(true);
    expect(state()).toMatchObject({ state: "missing", visible: true, phase: { step: "offer" } });
  });

  it("offers nothing where no tools can be installed, or when they are there after all", async () => {
    for (const status of [{ state: "ready", offer }, { state: "unsupported", offer: null }] as const) {
      useToolsStore.setState({ state: "unknown", offer: null, visible: false });
      vi.mocked(installer.status).mockResolvedValue(status);
      await expect(offerTools()).resolves.toBe(false);
      expect(state().visible).toBe(false);
    }
  });

  it("puts the offer in the place of an import that finds no working ffmpeg", async () => {
    vi.mocked(importer.chooseFolder).mockRejectedValue("importUnavailable");
    useToolsStore.setState({ state: "ready" });
    useImportStore.setState({ visible: true });
    await chooseFolder();
    expect(state()).toMatchObject({ state: "missing", visible: true });
    expect(useImportStore.getState()).toMatchObject({ visible: false, error: null });
  });

  it("keeps the import open with the error when there is nothing to offer or another reason", async () => {
    vi.mocked(importer.chooseFolder).mockRejectedValue("importUnavailable");
    vi.mocked(installer.status).mockResolvedValue({ state: "unsupported", offer: null });
    useToolsStore.setState({ state: "ready" });
    useImportStore.setState({ visible: true });
    await chooseFolder();
    expect(useImportStore.getState()).toMatchObject({ visible: true, error: "importUnavailable" });

    vi.mocked(installer.status).mockClear();
    vi.mocked(importer.chooseFolder).mockRejectedValue("storageFailed");
    await chooseFolder();
    expect(useImportStore.getState()).toMatchObject({ visible: true, error: "storageFailed" });
    expect(installer.status).not.toHaveBeenCalled();
    expect(state().visible).toBe(false);
  });

  it("runs one installation at a time", async () => {
    const download = pending<null>();
    vi.mocked(installer.download).mockReturnValue(download.promise);
    const first = state().download();
    await state().download();
    await state().pickArchive();
    state().decline();
    expect(installer.download).toHaveBeenCalledOnce();
    expect(installer.pickArchive).not.toHaveBeenCalled();
    expect(state().phase).toEqual({ step: "downloading", received: 0, total: 1000 });
    download.resolve(null);
    await first;
  });

  it("takes progress only while a step waits for it", async () => {
    const progress = { phase: "downloading", received: 500, total: 1000 } as const;
    const installing = { phase: "installing", received: 0, total: 1000 } as const;
    for (const step of ["offer", "declined", "done"] as const) {
      useToolsStore.setState({ phase: { step } });
      state().onProgress(progress);
      state().onProgress(installing);
      expect(state().phase).toEqual({ step });
    }

    useToolsStore.setState({ phase: { step: "choosing" } });
    state().onProgress(progress);
    expect(state().phase.step).toBe("choosing");
    state().onProgress(installing);
    state().onProgress(progress);
    expect(state().phase.step).toBe("installing");
  });

  it("freezes after a cancel and stays quiet about a failure that crossed it", async () => {
    const download = pending<null>();
    vi.mocked(installer.download).mockReturnValue(download.promise);
    const running = state().download();
    state().cancel();
    state().cancel();
    expect(installer.cancel).toHaveBeenCalledOnce();
    state().onProgress({ phase: "installing", received: 0, total: 1000 });
    expect(state().phase.step).toBe("downloading");
    download.reject("downloadFailed");
    await running;
    expect(state().phase.step).toBe("offer");
    expect(state().error).toBeNull();
    state().onProgress({ phase: "downloading", received: 900, total: 1000 });
    expect(state().phase.step).toBe("offer");
  });

  it("counts an installation that finished despite the cancel", async () => {
    const download = pending<null>();
    vi.mocked(installer.download).mockReturnValue(download.promise);
    const running = state().download();
    state().cancel();
    download.resolve(null);
    await running;
    expect(state().state).toBe("ready");
    expect(state().phase.step).toBe("done");
    expect(state().stopping).toBe(false);
  });

  it("offers again after a dismissal only on request, and works without storage", () => {
    const failing = vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new Error("denied");
    });
    state().show();
    state().hide();
    expect(state().visible).toBe(false);
    failing.mockRestore();
    state().show();
    state().hide();
    expect(localStorage.getItem("spotless.toolsOffer")).toBe("dismissed");
    openImport();
    expect(state().visible).toBe(true);
  });
});
