// SPDX-License-Identifier: GPL-3.0-or-later
import { deferred } from "../test-fixtures";
import { changesSettled, followLibrary, inTurn, libraryChanged, libraryVersion } from "./changes";

describe("changes in turn", () => {
  it("sends a change only after the one before it is answered, also when that one failed", async () => {
    expect(changesSettled()).toBeNull();
    const first = deferred<string>();
    const second = vi.fn(async () => "second");
    const failing = inTurn(() => first.promise);
    const following = inTurn(second);
    await Promise.resolve();
    expect(second).not.toHaveBeenCalled();
    first.reject("listChanged");
    await expect(failing).rejects.toBe("listChanged");
    await expect(following).resolves.toBe("second");
    await changesSettled();
    expect(changesSettled()).toBeNull();
  });

  it("is settled only once every change is answered", async () => {
    const answers = [deferred<void>(), deferred<void>()];
    const changes = answers.map((answer) => inTurn(() => answer.promise));
    const settled = vi.fn();
    void changesSettled()!.then(settled);
    answers[0]!.resolve();
    await changes[0];
    await Promise.resolve();
    expect(settled).not.toHaveBeenCalled();
    expect(changesSettled()).not.toBeNull();
    answers[1]!.resolve();
    await changes[1];
    await vi.waitFor(() => expect(settled).toHaveBeenCalledOnce());
    expect(changesSettled()).toBeNull();
  });

  it("tells its followers about every answered change, also a refused one, and about imports", async () => {
    const versions: number[] = [];
    const stop = followLibrary(() => versions.push(libraryVersion()));
    const start = libraryVersion();
    const answer = deferred<void>();
    const change = inTurn(() => answer.promise);
    expect(versions).toEqual([]);
    answer.resolve();
    await change;
    await inTurn(() => Promise.reject(new Error("refused"))).catch(() => {});
    await changesSettled();
    libraryChanged();
    expect(versions).toEqual([start + 1, start + 2, start + 3]);
    stop();
    libraryChanged();
    expect(versions).toHaveLength(3);
  });
});
