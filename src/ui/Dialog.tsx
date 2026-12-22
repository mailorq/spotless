// SPDX-License-Identifier: GPL-3.0-or-later
import { type ReactNode, useLayoutEffect, useRef } from "react";

interface DialogProps {
  open: boolean;
  /** Escape asks to close; the owner decides by changing `open`. */
  onClose: () => void;
  labelledBy: string;
  className?: string;
  children: ReactNode;
}

/**
 * A modal `<dialog>`: the browser keeps the focus inside it, makes the page behind it inert
 * and returns the focus to where it was when the dialog closes, or to the page when that is gone.
 * The first control marked `data-autofocus` takes the focus when it opens.
 */
export function Dialog({ open, onClose, labelledBy, className, children }: DialogProps) {
  const ref = useRef<HTMLDialogElement>(null);

  useLayoutEffect(() => {
    const dialog = ref.current;
    if (!dialog) return;
    if (open && !dialog.open) {
      dialog.showModal();
      dialog.querySelector<HTMLElement>("[data-autofocus]")?.focus();
    } else if (!open && dialog.open) {
      dialog.close();
      // What had the focus before can be gone by now, with a list that was replaced behind the dialog.
      if (document.activeElement === document.body) document.getElementById("main")?.focus();
    }
  }, [open]);

  return (
    <dialog
      ref={ref}
      className={className ? `dialog ${className}` : "dialog"}
      aria-labelledby={labelledBy}
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }}
    >
      {open && children}
    </dialog>
  );
}
