// SPDX-License-Identifier: GPL-3.0-or-later
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { installer, listenToTools } from "./tools";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));

const invokeMock = vi.mocked(invoke);

describe("ffmpeg commands", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockResolvedValue(null);
  });

  it("sends neither a link nor a path", async () => {
    await installer.status();
    await installer.download();
    await installer.pickArchive();
    await installer.cancel();
    expect(invokeMock.mock.calls).toEqual([
      ["tools_status", undefined],
      ["tools_download", undefined],
      ["tools_pick_archive", undefined],
      ["tools_cancel", undefined],
    ]);
  });

  it("passes the installation error codes through", async () => {
    const codes = ["downloadFailed", "wrongArchive", "noSpace", "installFailed", "toolsCancelled", "toolsBusy"];
    for (const code of codes) {
      invokeMock.mockRejectedValueOnce(code);
      await expect(installer.download()).rejects.toBe(code);
    }
  });
});

describe("ffmpeg events", () => {
  it("routes the progress to its listener", async () => {
    const handlers = new Map<string, (event: { payload: unknown }) => void>();
    const stop = vi.fn();
    vi.mocked(listen).mockImplementation(async (name, handler) => {
      handlers.set(name, handler as (event: { payload: unknown }) => void);
      return stop;
    });
    const onProgress = vi.fn();
    const unlisten = await listenToTools({ onProgress });
    const progress = { phase: "downloading", received: 1, total: 2 };
    handlers.get("tools://progress")?.({ payload: progress });
    expect(onProgress).toHaveBeenCalledWith(progress);
    unlisten();
    expect(stop).toHaveBeenCalledOnce();
  });
});
