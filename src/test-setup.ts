// SPDX-License-Identifier: GPL-3.0-or-later
import "@testing-library/jest-dom/vitest";

// jsdom does no layout. The list virtualizer reads the size of its scroll container, so every
// element reports the same viewport: about thirteen 56 px rows.
Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, get: () => 720 });
Object.defineProperty(HTMLElement.prototype, "clientWidth", { configurable: true, get: () => 1024 });

// jsdom has the dialog element without its modal behaviour; the tests observe `open` only.
if (typeof HTMLDialogElement.prototype.showModal !== "function") {
  HTMLDialogElement.prototype.showModal = function showModal(this: HTMLDialogElement) {
    this.setAttribute("open", "");
  };
  HTMLDialogElement.prototype.close = function close(this: HTMLDialogElement) {
    this.removeAttribute("open");
    this.dispatchEvent(new Event("close"));
  };
}
