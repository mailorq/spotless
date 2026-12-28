// SPDX-License-Identifier: GPL-3.0-or-later
import { type KeyboardEvent, useEffect, useLayoutEffect, useRef } from "react";
import { createPortal } from "react-dom";

export interface MenuItem {
  key: string;
  label: string;
  /** Stays in the menu and can be reached, but does nothing. */
  disabled?: boolean;
  onSelect: () => void;
}

interface MenuProps {
  label: string;
  /** Shown above the items when the menu needs to say what it is for. */
  title?: string;
  items: MenuItem[];
  /** Viewport coordinates of the pointer, or of the row the keyboard opened the menu for. */
  x: number;
  y: number;
  /** `restoreFocus` is false when the menu closes because the user clicked elsewhere. */
  onClose: (restoreFocus: boolean) => void;
}

/** A context menu: arrow keys move, Enter or Space choose, Escape and Tab close. */
export function Menu({ label, title, items, x, y, onClose }: MenuProps) {
  const ref = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    const menu = ref.current;
    if (!menu) return;
    // Kept inside the window; the size is only known once the menu is laid out.
    const { width, height } = menu.getBoundingClientRect();
    menu.style.left = `${Math.max(0, Math.min(x, window.innerWidth - width))}px`;
    menu.style.top = `${Math.max(0, Math.min(y, window.innerHeight - height))}px`;
    menu.querySelector<HTMLElement>('[role="menuitem"]')?.focus();
  }, [x, y]);

  useEffect(() => {
    const onPointerDown = (event: PointerEvent) => {
      if (!ref.current?.contains(event.target as Node)) onClose(false);
    };
    // Another window came to the front; the user finds the focus where it was when they come back.
    // In a window of another size the menu would be beside what it was opened for, or outside.
    const onWindowChange = () => onClose(true);
    document.addEventListener("pointerdown", onPointerDown, true);
    window.addEventListener("blur", onWindowChange);
    window.addEventListener("resize", onWindowChange);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown, true);
      window.removeEventListener("blur", onWindowChange);
      window.removeEventListener("resize", onWindowChange);
    };
  }, [onClose]);

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const entries = Array.from(ref.current?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? []);
    const at = entries.indexOf(document.activeElement as HTMLElement);
    let next: HTMLElement | undefined;
    switch (event.key) {
      case "ArrowDown":
        next = entries[(at + 1) % entries.length];
        break;
      case "ArrowUp":
        next = entries[(at - 1 + entries.length) % entries.length];
        break;
      case "Home":
        next = entries[0];
        break;
      case "End":
        next = entries[entries.length - 1];
        break;
      case "Escape":
        event.preventDefault();
        event.stopPropagation();
        onClose(true);
        return;
      case "Tab":
        event.preventDefault();
        onClose(true);
        return;
      default:
        return;
    }
    event.preventDefault();
    next?.focus();
  };

  return createPortal(
    <div ref={ref} className="menu" role="menu" aria-label={label} onKeyDown={onKeyDown}>
      {title !== undefined && (
        <p className="menu__title" aria-hidden="true">
          {title}
        </p>
      )}
      {items.map((item) => (
        <button
          key={item.key}
          type="button"
          role="menuitem"
          tabIndex={-1}
          className="menu__item"
          aria-disabled={item.disabled || undefined}
          onClick={() => {
            if (item.disabled) return;
            onClose(true);
            item.onSelect();
          }}
        >
          {item.label}
        </button>
      ))}
    </div>,
    document.body,
  );
}
