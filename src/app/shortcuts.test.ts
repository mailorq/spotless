// SPDX-License-Identifier: GPL-3.0-or-later
import { player } from "../ipc/player";
import { shortcutFor, wantsSearch } from "./shortcuts";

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

  it("leaves keys that a list already used and keys inside dialogs and menus", () => {
    const used = key({ key: " ", cancelable: true });
    used.preventDefault();
    expect(shortcutFor(used)).toBeNull();
    const dialog = document.createElement("dialog");
    const text = document.createElement("p");
    dialog.append(text);
    expect(shortcutFor(key({ key: " " }, text))).toBeNull();
    const menu = document.createElement("div");
    menu.setAttribute("role", "menu");
    const entry = document.createElement("div");
    menu.append(entry);
    expect(shortcutFor(key({ key: "ArrowRight", ctrlKey: true }, entry))).toBeNull();
  });
});

describe("wantsSearch", () => {
  afterEach(() => document.body.replaceChildren());

  it("takes the command key with F, by its letter or by its place, from controls too", () => {
    expect(wantsSearch(key({ key: "f", ctrlKey: true }))).toBe(true);
    expect(wantsSearch(key({ key: "f", metaKey: true }))).toBe(true);
    expect(wantsSearch(key({ key: "а", code: "KeyF", ctrlKey: true }))).toBe(true);
    expect(wantsSearch(key({ key: "f", ctrlKey: true }, document.createElement("input")))).toBe(true);
  });

  it("ignores F alone, with other modifiers and another letter in its place", () => {
    expect(wantsSearch(key({ key: "f" }))).toBe(false);
    expect(wantsSearch(key({ key: "F", ctrlKey: true, shiftKey: true }))).toBe(false);
    expect(wantsSearch(key({ key: "f", ctrlKey: true, altKey: true }))).toBe(false);
    expect(wantsSearch(key({ key: "u", code: "KeyF", ctrlKey: true }))).toBe(false);
  });

  it("stays out of an open dialog and an open menu, wherever the focus is", () => {
    const dialog = document.createElement("dialog");
    document.body.append(dialog);
    expect(wantsSearch(key({ key: "f", ctrlKey: true }))).toBe(true);
    dialog.setAttribute("open", "");
    expect(wantsSearch(key({ key: "f", ctrlKey: true }))).toBe(false);
    const menu = document.createElement("div");
    menu.setAttribute("role", "menu");
    dialog.replaceWith(menu);
    expect(wantsSearch(key({ key: "f", ctrlKey: true }))).toBe(false);
  });
});
