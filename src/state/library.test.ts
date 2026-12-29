// SPDX-License-Identifier: GPL-3.0-or-later
import { track } from "../test-fixtures";
import { libraryProblem, useLibraryStore } from "./library";

describe("library store", () => {
  beforeEach(() => useLibraryStore.setState({ byId: new Map() }));

  it("remembers every loaded track by id and keeps the newest copy", () => {
    useLibraryStore.getState().remember([track("a"), track("b")]);
    useLibraryStore.getState().remember([track("b", { title: "Renamed" })]);
    const { byId } = useLibraryStore.getState();
    expect([...byId.keys()]).toEqual(["a", "b"]);
    expect(byId.get("b")?.title).toBe("Renamed");
  });

  it("tells of tracks that arrive and of nothing when none do", () => {
    const heard = vi.fn();
    const stop = useLibraryStore.subscribe(heard);
    useLibraryStore.getState().remember([]);
    expect(heard).not.toHaveBeenCalled();
    const { revision } = useLibraryStore.getState();
    useLibraryStore.getState().remember([track("a")]);
    expect(heard).toHaveBeenCalledOnce();
    expect(useLibraryStore.getState().revision).not.toBe(revision);
    stop();
  });

  it("tells problems of the library from failures of one list", () => {
    expect(libraryProblem("libraryLocked")).toBe("locked");
    expect(libraryProblem("libraryTooNew")).toBe("tooNew");
    expect(libraryProblem("libraryUnavailable")).toBe("other");
    expect(libraryProblem("storageFailed")).toBeNull();
    expect(libraryProblem(null)).toBeNull();
  });
});
