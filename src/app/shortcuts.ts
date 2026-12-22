// SPDX-License-Identifier: GPL-3.0-or-later
import { useEffect } from "react";
import { player } from "../ipc/player";
import { hasCommand } from "../ui/keys";

/**
 * Elements that handle the keys themselves, such as sliders, buttons and text fields, and
 * everything inside a dialog or a menu, which own the keyboard while they are open.
 */
function handlesKeys(target: EventTarget | null): boolean {
  return (
    target instanceof HTMLElement &&
    (target.isContentEditable ||
      ["INPUT", "SELECT", "TEXTAREA", "BUTTON"].includes(target.tagName) ||
      target.closest("dialog, [role='menu']") !== null)
  );
}

/** Space plays or pauses; Ctrl (Cmd on macOS) with the arrow keys skips tracks. */
export function shortcutFor(event: KeyboardEvent): (() => Promise<void>) | null {
  // A list that used the key, such as Space choosing an entry of the library, already handled it.
  if (event.defaultPrevented || event.repeat || event.altKey || handlesKeys(event.target)) {
    return null;
  }
  const command = hasCommand(event);
  if (event.key === " " && !command && !event.shiftKey) {
    return player.toggle;
  }
  if (command && !event.shiftKey && event.key === "ArrowRight") {
    return player.next;
  }
  if (command && !event.shiftKey && event.key === "ArrowLeft") {
    return player.previous;
  }
  return null;
}

export function useShortcuts() {
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const action = shortcutFor(event);
      if (action) {
        event.preventDefault();
        action().catch(() => {});
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);
}
