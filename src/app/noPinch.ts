// SPDX-License-Identifier: GPL-3.0-or-later
import { useEffect } from "react";

/** Whether the user holds Ctrl, as far as the window saw it. */
let held = false;

function onKey(event: KeyboardEvent) {
  if (event.key === "Control") held = event.type === "keydown";
}

function onBlur() {
  held = false;
}

/**
 * A pinch on a touchpad arrives as a wheel with a Ctrl that nobody holds. It would enlarge the page
 * like a picture, and what is enlarged can be pushed around in the window. The zoom with the keyboard
 * and with Ctrl and the wheel lays the page out again and stays; styles.css stops a pinch by touch.
 */
function onWheel(event: WheelEvent) {
  if (event.ctrlKey && !held) event.preventDefault();
}

export function useNoPinch() {
  useEffect(() => {
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("keyup", onKey, true);
    window.addEventListener("blur", onBlur);
    window.addEventListener("wheel", onWheel, { capture: true, passive: false });
    return () => {
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("keyup", onKey, true);
      window.removeEventListener("blur", onBlur);
      window.removeEventListener("wheel", onWheel, true);
    };
  }, []);
}
