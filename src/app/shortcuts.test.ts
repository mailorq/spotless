// SPDX-License-Identifier: GPL-3.0-or-later
import { player } from "../ipc/player";
import { shortcutFor } from "./shortcuts";

vi.mock("../ipc/player", () => ({ player: { toggle: vi.fn(), next: vi.fn(), previous: vi.fn() } }));

function key(init: KeyboardEventInit, target: EventTarget = document.body): KeyboardEvent {
  const event = new KeyboardEvent("keydown", init);
  Object.defineProperty(event, "target", { value: target });
  return event;
}

describe("shortcutFor", () => {
  it("maps space and the arrow keys with Ctrl or Cmd", () => {
    expect(shortcutFor(key({ key: " " }))).toBe(player.toggle);
    expect(shortcutFor(key({ key: "ArrowRight", ctrlKey: true }))).toBe(player.next);
    expect(shortcutFor(key({ key: "ArrowLeft", metaKey: true }))).toBe(player.previous);
  });

  it("leaves keys to controls and ignores other combinations", () => {
    for (const tag of ["input", "button", "select", "textarea"]) {
      expect(shortcutFor(key({ key: " " }, document.createElement(tag)))).toBeNull();
    }
    expect(shortcutFor(key({ key: "ArrowRight" }))).toBeNull();
    expect(shortcutFor(key({ key: " ", repeat: true }))).toBeNull();
    expect(shortcutFor(key({ key: " ", altKey: true }))).toBeNull();
    expect(shortcutFor(key({ key: "ArrowRight", ctrlKey: true, shiftKey: true }))).toBeNull();
  });
});
