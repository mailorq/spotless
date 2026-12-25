// SPDX-License-Identifier: GPL-3.0-or-later
import { invoke } from "@tauri-apps/api/core";
import { locations } from "./location";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const invokeMock = vi.mocked(invoke);

describe("library location commands", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockResolvedValue(null);
  });

  it("refers to a folder by the id of its offer and never sends a path", async () => {
    await locations.current();
    await locations.suggest();
    await locations.chooseFolder();
    await locations.use(7);
    await locations.retry();
    expect(invokeMock.mock.calls).toEqual([
      ["library_location", undefined],
      ["library_suggest", undefined],
      ["library_choose_folder", undefined],
      ["library_use", { folder: 7 }],
      ["library_retry", undefined],
    ]);
  });

  it("passes the location error codes through", async () => {
    for (const code of ["libraryNotChosen", "libraryMissing", "libraryDamaged", "networkFolder", "folderTaken", "folderReserved", "libraryBusy"]) {
      invokeMock.mockRejectedValueOnce(code);
      await expect(locations.use(1)).rejects.toBe(code);
    }
  });
});
