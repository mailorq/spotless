// SPDX-License-Identifier: GPL-3.0-or-later
import { useEffect } from "react";

/** Lists with one tab stop, which moves to the entry that takes the place of one that is gone. */
const LISTS = '[role="listbox"], [role="grid"], #album-wall, #queue-panel';

/** The element that had the focus last, then what is around it, the closest first. */
let around: Element[] = [];

function lost(element: Element): boolean {
  return !element.isConnected || element.matches(":disabled") || element.closest("[inert]") !== null;
}

function heir(): HTMLElement | null {
  for (const element of around) {
    if (lost(element)) continue;
    const stop = element.matches(LISTS) ? element.querySelector<HTMLElement>('[tabindex="0"]') : null;
    if (stop !== null) return stop;
    if (element instanceof HTMLDialogElement && element.open) {
      return element.querySelector<HTMLElement>("[data-autofocus]") ?? element.querySelector("button");
    }
    if (element instanceof HTMLElement && element.hasAttribute("tabindex")) return element;
  }
  return document.getElementById("main");
}

function keep() {
  const active = document.activeElement;
  if (around[0] === undefined || !lost(around[0])) return;
  if (active !== null && active !== document.body && !lost(active)) return;
  // Not scrolled to: a list that was read again in the background would jump.
  heir()?.focus({ preventScroll: true });
}

function onFocusIn(event: FocusEvent) {
  around = event.composedPath().filter((target) => target instanceof Element);
}

/** A click on an empty place gives the focus up; it is not brought back when the element goes later. */
function onFocusOut() {
  queueMicrotask(() => {
    if (document.activeElement === document.body && around[0] !== undefined && !lost(around[0])) around = [];
  });
}

/**
 * The browser drops the focus to the page when its element is removed, disabled or made inert, and
 * the keyboard and a screen reader lose their place. This hands it to the next entry of the same
 * list, else to the closest thing around that can have it, else to the open view. A component that
 * knows a better place moves the focus in the same commit or explicitly.
 */
export function useKeptFocus() {
  useEffect(() => {
    const observer = new MutationObserver(keep);
    observer.observe(document.body, {
      childList: true,
      subtree: true,
      attributes: true,
      attributeFilter: ["disabled", "inert"],
    });
    document.addEventListener("focusin", onFocusIn);
    document.addEventListener("focusout", onFocusOut);
    return () => {
      observer.disconnect();
      document.removeEventListener("focusin", onFocusIn);
      document.removeEventListener("focusout", onFocusOut);
      around = [];
    };
  }, []);
}
