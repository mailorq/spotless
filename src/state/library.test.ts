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

  it("keeps the same map when nothing arrives", () => {
    const before = useLibraryStore.getState().byId;
    useLibraryStore.getState().remember([]);
    expect(useLibraryStore.getState().byId).toBe(before);
  });

  it("tells problems of the library from failures of one list", () => {
    expect(libraryProblem("libraryLocked")).toBe("locked");
    expect(libraryProblem("libraryTooNew")).toBe("tooNew");
    expect(libraryProblem("libraryUnavailable")).toBe("other");
    expect(libraryProblem("storageFailed")).toBeNull();
    expect(libraryProblem(null)).toBeNull();
  });
});
