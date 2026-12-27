// SPDX-License-Identifier: GPL-3.0-or-later
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { listenToUpdates, updater } from "./updates";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));

const invokeMock = vi.mocked(invoke);

describe("update commands", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockResolvedValue(null);
  });

  it("sends neither a link nor a version", async () => {
    await updater.check();
    await updater.install();
    await updater.cancel();
    await updater.openPage();
    expect(invokeMock.mock.calls).toEqual([
      ["update_check", undefined],
      ["update_install", undefined],
      ["update_cancel", undefined],
      ["update_open_page", undefined],
    ]);
  });

  it("passes the error codes of an update through", async () => {
    const codes = [
      "updateCheckFailed",
      "updateDownloadFailed",
      "updateRefused",
      "updateCancelled",
      "updateBusy",
      "updateNotStarted",
      "updateOtherWindow",
      "importRunning",
      "toolsBusy",
      "invalidInput",
    ];
    for (const code of codes) {
      invokeMock.mockRejectedValueOnce(code);
      await expect(updater.install()).rejects.toBe(code);
    }
  });
});

describe("update events", () => {
  it("routes the progress to its listener", async () => {
    const handlers = new Map<string, (event: { payload: unknown }) => void>();
    const stop = vi.fn();
    vi.mocked(listen).mockImplementation(async (name, handler) => {
      handlers.set(name, handler as (event: { payload: unknown }) => void);
      return stop;
    });
    const onProgress = vi.fn();
    const unlisten = await listenToUpdates({ onProgress });
    const progress = { phase: "downloading", received: 1, total: null };
    handlers.get("update://progress")?.({ payload: progress });
    expect(onProgress).toHaveBeenCalledWith(progress);
    unlisten();
    expect(stop).toHaveBeenCalledOnce();
  });
});
