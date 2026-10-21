// SPDX-License-Identifier: GPL-3.0-or-later
import { fireEvent, render, screen } from "@testing-library/react";
import { App } from "./App";
import { useLocaleStore } from "./i18n";
import { library, listenToPlayer, player } from "./ipc/player";

vi.mock("./ipc/player", () => ({
  listenToPlayer: vi.fn(),
  player: { snapshot: vi.fn(), toggle: vi.fn(), next: vi.fn(), previous: vi.fn() },
  library: { tracks: vi.fn() },
}));

describe("App", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useLocaleStore.setState({ locale: "en" });
    vi.mocked(listenToPlayer).mockResolvedValue(() => {});
    vi.mocked(player.snapshot).mockResolvedValue({ state: null, queue: null, position: null });
    vi.mocked(player.toggle).mockResolvedValue(undefined);
    vi.mocked(library.tracks).mockResolvedValue([]);
  });

  it("renders the application title as a level 1 heading", () => {
    render(<App />);
    expect(screen.getByRole("heading", { level: 1, name: "Spotless" })).toBeInTheDocument();
  });

  it("connects to the player and loads the library on start", async () => {
    render(<App />);
    expect(await screen.findByRole("heading", { name: "Your library is empty" })).toBeInTheDocument();
    expect(listenToPlayer).toHaveBeenCalledOnce();
    expect(library.tracks).toHaveBeenCalledOnce();
  });

  it("switches the language of the whole interface", async () => {
    render(<App />);
    fireEvent.change(screen.getByRole("combobox", { name: "Language" }), { target: { value: "ru" } });
    expect(await screen.findByRole("heading", { name: "Медиатека пуста" })).toBeInTheDocument();
    expect(document.documentElement.lang).toBe("ru");
  });

  it("hides and shows the queue", () => {
    render(<App />);
    expect(screen.getByRole("complementary", { name: "Queue" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Hide the queue" }));
    expect(screen.queryByRole("complementary", { name: "Queue" })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Show the queue" }));
    expect(screen.getByRole("complementary", { name: "Queue" })).toBeInTheDocument();
  });

  it("toggles playback with the space key outside of controls", () => {
    render(<App />);
    fireEvent.keyDown(document.body, { key: " " });
    expect(player.toggle).toHaveBeenCalledOnce();
    fireEvent.keyDown(screen.getByRole("combobox", { name: "Theme" }), { key: " " });
    expect(player.toggle).toHaveBeenCalledOnce();
  });
});
