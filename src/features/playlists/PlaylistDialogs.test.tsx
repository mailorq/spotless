// SPDX-License-Identifier: GPL-3.0-or-later
import { mockConvertFileSrc } from "@tauri-apps/api/mocks";
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { library } from "../../ipc/library";
import { type PlaylistCard, playlists } from "../../ipc/playlists";
import { useBrowseStore } from "../../state/browse";
import { usePlaylists } from "../../state/library";
import { useNoticeStore } from "../../state/notices";
import { type PlaylistDialog, usePlaylistDialogs } from "../../state/playlistDialogs";
import { deferred, pagesOf, playlist, settle, tracks } from "../../test-fixtures";
import { PlaylistDialogs } from "./PlaylistDialogs";

vi.mock("../../ipc/library", () => ({ MAX_PAGE: 500, library: { tracks: vi.fn() }, listenToLibrary: vi.fn() }));
vi.mock("../../ipc/playlists", () => ({
  MAX_PLAYLIST_NAME: 200,
  MAX_PLAYLIST_TRACKS: 100_000,
  playlists: { list: vi.fn(), tracks: vi.fn(), create: vi.fn(), rename: vi.fn(), delete: vi.fn(), add: vi.fn() },
}));

const view = () => useBrowseStore.getState().view;
const notice = () => useNoticeStore.getState().notice;
const field = () => screen.getByRole<HTMLInputElement>("textbox", { name: "Name" });
const button = (name: string) => screen.getByRole("button", { name });
const options = () => screen.getAllByRole("option").map((option) => option.getAttribute("aria-label"));

async function show(dialog: PlaylistDialog, cards: PlaylistCard[] = [playlist("pl1"), playlist("pl2")]) {
  const source = pagesOf(cards);
  vi.mocked(playlists.list).mockImplementation(source);
  await usePlaylists.getState().open(playlists.list);
  render(
    <>
      <main id="main" tabIndex={-1} />
      <PlaylistDialogs />
    </>,
  );
  act(() => usePlaylistDialogs.getState().open(dialog));
  return source;
}

async function type(name: string) {
  fireEvent.change(field(), { target: { value: name } });
  fireEvent.submit(field().form!);
  await settle();
}

beforeEach(async () => {
  vi.resetAllMocks();
  usePlaylistDialogs.setState({ dialog: null, focusAfter: null });
  useNoticeStore.setState({ notice: null, announcement: null });
  vi.mocked(library.tracks).mockImplementation(pagesOf(tracks(1)));
  vi.mocked(playlists.tracks).mockResolvedValue([]);
  useBrowseStore.getState().open({ kind: "all" });
  await settle();
});

describe("a new playlist", () => {
  it("is made with the trimmed name and opens", async () => {
    vi.mocked(playlists.create).mockResolvedValue(playlist("new", { name: "Road", trackCount: 0 }));
    await show({ kind: "create" });
    expect(screen.getByRole("dialog", { name: "New playlist" })).toBeInTheDocument();
    expect(document.activeElement).toBe(field());
    await type("  Road ");
    expect(playlists.create).toHaveBeenCalledWith("Road", []);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(view()).toMatchObject({ kind: "playlist", playlist: { id: "new", name: "Road" } });
    expect(document.activeElement).toBe(document.getElementById("main"));
  });

  it("takes a name as long as the library does, whatever its characters", async () => {
    await show({ kind: "create" });
    await type("\u{1F3B5}".repeat(201));
    expect(playlists.create).toHaveBeenCalledWith("\u{1F3B5}".repeat(200), []);
  });

  it("asks for a name when there is none", async () => {
    await show({ kind: "create" });
    await type("   ");
    expect(playlists.create).not.toHaveBeenCalled();
    expect(screen.getByRole("alert")).toHaveTextContent("Give the playlist a name.");
    expect(field()).toBeInvalid();
    expect(field()).toHaveAccessibleDescription("Give the playlist a name.");
    fireEvent.change(field(), { target: { value: "R" } });
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("keeps the text when the name or the write is refused", async () => {
    vi.mocked(playlists.create).mockRejectedValueOnce("playlistName").mockRejectedValueOnce("noSpace");
    await show({ kind: "create" });
    await type("Bad");
    expect(field()).toHaveValue("Bad");
    expect(field()).toHaveAccessibleDescription(/This name cannot be used/);
    await type("Good");
    expect(field()).toHaveValue("Good");
    expect(field()).toBeValid();
    expect(screen.getByRole("alert")).toHaveTextContent("not enough free space");
    expect(view()).toEqual({ kind: "all" });
  });

  it("is made once, however often the form is sent, and does not open after the dialog was closed", async () => {
    const answer = deferred<PlaylistCard>();
    vi.mocked(playlists.create).mockReturnValue(answer.promise);
    await show({ kind: "create" });
    await type("Road");
    await type("Road");
    expect(playlists.create).toHaveBeenCalledOnce();
    fireEvent.click(button("Cancel"));
    answer.resolve(playlist("new", { name: "Road" }));
    await settle();
    expect(view()).toEqual({ kind: "all" });
    expect(usePlaylists.getState().items.map(({ id }) => id)).toEqual(["pl1", "pl2", "new"]);
  });

  it("tells of a failure that comes after the dialog was closed", async () => {
    const answer = deferred<PlaylistCard>();
    vi.mocked(playlists.create).mockReturnValue(answer.promise);
    await show({ kind: "create" });
    await type("Road");
    fireEvent.click(button("Close"));
    answer.reject("storageFailed");
    await settle();
    expect(notice()).toMatchObject({ error: "storageFailed" });
  });
});

describe("renaming a playlist", () => {
  it("starts from the old name and changes it everywhere", async () => {
    vi.mocked(playlists.rename).mockResolvedValue(playlist("pl1", { name: "Night" }));
    await show({ kind: "rename", playlist: playlist("pl1") });
    expect(field()).toHaveValue("Playlist pl1");
    expect(field().selectionEnd).toBe("Playlist pl1".length);
    await type("Night");
    expect(playlists.rename).toHaveBeenCalledWith("pl1", "Night");
    expect(usePlaylists.getState().items[0]?.name).toBe("Night");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("sends nothing when the name stays the same", async () => {
    await show({ kind: "rename", playlist: playlist("pl1") });
    await type("Playlist pl1 ");
    expect(playlists.rename).not.toHaveBeenCalled();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("says in place that the playlist is gone", async () => {
    vi.mocked(playlists.rename).mockRejectedValue("playlistMissing");
    await show({ kind: "rename", playlist: playlist("pl1") });
    await type("Night");
    expect(screen.getByRole("alert")).toHaveTextContent("This playlist no longer exists.");
    expect(field()).toHaveValue("Night");
  });
});

describe("deleting a playlist", () => {
  it("asks first, with the focus on the way out", async () => {
    await show({ kind: "delete", playlist: playlist("pl1", { name: "Road" }), from: "view" });
    expect(screen.getByRole("dialog", { name: "Delete “Road”?" })).toBeInTheDocument();
    expect(document.activeElement).toBe(button("Cancel"));
    expect(button("Cancel")).toHaveAccessibleDescription(/tracks stay in your library/);
    fireEvent.click(button("Cancel"));
    expect(playlists.delete).not.toHaveBeenCalled();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("closes the open view of the playlist and moves the focus to what is left", async () => {
    vi.mocked(playlists.delete).mockResolvedValue(null);
    useBrowseStore.getState().open({ kind: "playlist", playlist: playlist("pl1") });
    await show({ kind: "delete", playlist: playlist("pl1"), from: "panel" });
    fireEvent.click(button("Delete playlist"));
    await settle();
    expect(playlists.delete).toHaveBeenCalledWith("pl1");
    expect(view()).toEqual({ kind: "all" });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(document.activeElement).toBe(document.getElementById("main"));
  });

  it("stays open with the reason when it fails", async () => {
    vi.mocked(playlists.delete).mockRejectedValue("storageFailed");
    await show({ kind: "delete", playlist: playlist("pl1"), from: "panel" });
    fireEvent.click(button("Delete playlist"));
    await settle();
    expect(screen.getByRole("alert")).toHaveTextContent("could not be read or written");
    expect(usePlaylists.getState().items).toHaveLength(2);
  });
});

describe("adding to a playlist", () => {
  const add = (...trackIds: string[]): PlaylistDialog => ({ kind: "add", trackIds });

  it("shows the cover of each playlist", async () => {
    mockConvertFileSrc("windows");
    await show(add("a"), [playlist("pl1", { cover: "c1" }), playlist("pl2")]);
    const pictures = screen.getAllByRole("option").map((option) => option.querySelector("img")?.getAttribute("src"));
    expect(pictures).toEqual(["http://cover.localhost/c1-small", undefined]);
  });

  it("adds to the chosen playlist and says so; the view stays", async () => {
    vi.mocked(playlists.add).mockResolvedValue({ added: 3, duplicates: 0 });
    await show(add("a", "b", "c"));
    expect(options()).toEqual(["Playlist pl1, 3 tracks", "Playlist pl2, 3 tracks"]);
    fireEvent.click(screen.getByRole("option", { name: /pl2/ }));
    await settle();
    expect(playlists.add).toHaveBeenCalledWith("pl2", ["a", "b", "c"], "ask");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(notice()).toMatchObject({ text: "Added 3 tracks to “Playlist pl2”" });
    expect(usePlaylists.getState().items[1]?.trackCount).toBe(6);
    expect(view()).toEqual({ kind: "all" });
  });

  it("is used with the keyboard alone", async () => {
    vi.mocked(playlists.add).mockResolvedValue({ added: 1, duplicates: 0 });
    await show(add("a"));
    expect(document.activeElement).toHaveAccessibleName(/pl1/);
    fireEvent.keyDown(document.activeElement!, { key: "ArrowDown" });
    expect(document.activeElement).toHaveAccessibleName(/pl2/);
    fireEvent.keyDown(document.activeElement!, { key: "Enter" });
    await settle();
    expect(playlists.add).toHaveBeenCalledWith("pl2", ["a"], "ask");
  });

  it("asks before one track goes in twice", async () => {
    vi.mocked(playlists.add).mockResolvedValueOnce({ added: 0, duplicates: 1 });
    await show(add("a"), [playlist("pl1", { name: "Road" })]);
    fireEvent.click(screen.getByRole("option"));
    await settle();
    const text = "This track is already in “Road”.";
    expect(screen.getByText(text)).toBeInTheDocument();
    expect(document.activeElement).toBe(button("Do not add"));
    expect(button("Do not add")).toHaveAccessibleDescription(text);
    expect(notice()).toBeNull();
    vi.mocked(playlists.add).mockResolvedValueOnce({ added: 1, duplicates: 1 });
    fireEvent.click(button("Add again"));
    await settle();
    expect(playlists.add).toHaveBeenLastCalledWith("pl1", ["a"], "add");
    expect(notice()).toMatchObject({ text: "Added 1 track to “Road”" });
  });

  it("adds nothing when the answer is no", async () => {
    vi.mocked(playlists.add).mockResolvedValueOnce({ added: 0, duplicates: 2 });
    await show(add("a", "b"), [playlist("pl1", { name: "Road" })]);
    fireEvent.click(screen.getByRole("option"));
    await settle();
    expect(screen.getByText("All 2 tracks are already in “Road”.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Add only the new ones" })).not.toBeInTheDocument();
    fireEvent.click(button("Do not add"));
    expect(playlists.add).toHaveBeenCalledOnce();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(notice()).toBeNull();
  });

  it("offers only the new ones when some of several are there", async () => {
    vi.mocked(playlists.add).mockResolvedValueOnce({ added: 0, duplicates: 2 });
    await show(add("a", "b", "c"), [playlist("pl1", { name: "Road" })]);
    fireEvent.click(screen.getByRole("option"));
    await settle();
    expect(screen.getByText("2 of 3 tracks are already in “Road”.")).toBeInTheDocument();
    expect(button("Add all")).toBeInTheDocument();
    expect(button("Cancel")).toBeInTheDocument();
    vi.mocked(playlists.add).mockResolvedValueOnce({ added: 1, duplicates: 2 });
    fireEvent.click(button("Add only the new ones"));
    await settle();
    expect(playlists.add).toHaveBeenLastCalledWith("pl1", ["a", "b", "c"], "skip");
    expect(notice()).toMatchObject({ text: "Added 1 track to “Road”" });
  });

  it("makes a new playlist of the tracks on the spot and keeps the view", async () => {
    vi.mocked(playlists.create).mockResolvedValue(playlist("new", { name: "Road", trackCount: 2 }));
    await show(add("a", "b"));
    fireEvent.click(button("New playlist"));
    expect(screen.getByText("2 tracks go into it.")).toBeInTheDocument();
    expect(document.activeElement).toBe(field());
    fireEvent.click(button("Back"));
    expect(screen.getAllByRole("option")).toHaveLength(2);
    fireEvent.click(button("New playlist"));
    await type("Road");
    expect(playlists.create).toHaveBeenCalledWith("Road", ["a", "b"]);
    expect(notice()).toMatchObject({ text: "Added 2 tracks to “Road”" });
    expect(view()).toEqual({ kind: "all" });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("goes straight to the form while there is no playlist", async () => {
    await show(add("a"), []);
    expect(document.activeElement).toBe(field());
    expect(screen.queryByRole("button", { name: "Back" })).not.toBeInTheDocument();
    fireEvent.click(button("Cancel"));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("loads every playlist, renders a window of them and finds one by its name", async () => {
    const many = Array.from({ length: 700 }, (_, index) => playlist(`p${index}`, { name: `Mix ${index}` }));
    const source = await show(add("a"), many);
    await settle();
    expect(source).toHaveBeenCalledTimes(2);
    expect(usePlaylists.getState().items).toHaveLength(700);
    expect(screen.getAllByRole("option").length).toBeLessThan(60);
    const find = screen.getByRole("searchbox", { name: "Find a playlist" });
    expect(document.activeElement).toBe(find);
    fireEvent.change(find, { target: { value: "MIX 69" } });
    expect(options()).toHaveLength(11);
    fireEvent.keyDown(find, { key: "ArrowDown" });
    expect(document.activeElement).toHaveAccessibleName("Mix 69, 3 tracks");
    fireEvent.change(find, { target: { value: "nothing" } });
    expect(screen.getByRole("status")).toHaveTextContent("No playlist has this in its name.");
  });

  it("offers to load the playlists again when that failed", async () => {
    vi.mocked(playlists.list).mockRejectedValue("storageFailed");
    await usePlaylists.getState().open(playlists.list);
    render(<PlaylistDialogs />);
    act(() => usePlaylistDialogs.getState().open(add("a")));
    await settle();
    expect(screen.getByRole("alert")).toHaveTextContent("The playlists could not be loaded.");
    vi.mocked(playlists.list).mockImplementation(pagesOf([playlist("pl1")]));
    const again = within(screen.getByRole("alert")).getByRole("button", { name: "Try again" });
    act(() => again.focus());
    fireEvent.click(again);
    await settle();
    expect(options()).toEqual(["Playlist pl1, 3 tracks"]);
    expect(screen.getByRole("option")).toHaveFocus();
  });

  it("returns to the list with the reason when the playlist did not take the tracks", async () => {
    vi.mocked(playlists.add).mockResolvedValueOnce({ added: 0, duplicates: 1 }).mockRejectedValueOnce("playlistFull");
    await show(add("a"));
    fireEvent.click(screen.getByRole("option", { name: /pl1/ }));
    await settle();
    fireEvent.click(button("Add again"));
    await settle();
    expect(screen.getByRole("alert")).toHaveTextContent("holds up to 100,000 tracks");
    expect(options()).toHaveLength(2);
    fireEvent.click(button("New playlist"));
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });
});
