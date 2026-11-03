// SPDX-License-Identifier: GPL-3.0-or-later
// Simple geometric icons drawn for this project on a 24 by 24 grid.

const PATHS = {
  play: "M7 4.5v15l12-7.5z",
  pause: "M6 4.5h4.5v15H6zM13.5 4.5H18v15h-4.5z",
  next: "M5 5v14l9.5-7zM15.5 5H18v14h-2.5z",
  previous: "M19 5v14L9.5 12zM6 5h2.5v14H6z",
  shuffle:
    "M3 7h3.6l7.8 10H18v-2.5l3.5 3.5-3.5 3.5V19h-4.6L5.6 9H3zM14.4 7H18V4.5L21.5 8 18 11.5V9h-2.6l-2 2.6-1.3-1.7zM3 17h2.6l2-2.6 1.3 1.7-2.3 2.9H3z",
  repeat: "M4 11V8.5A2.5 2.5 0 0 1 6.5 6H17V3.5L20.5 7 17 10.5V8H6.5a.5.5 0 0 0-.5.5V11zM20 13v2.5a2.5 2.5 0 0 1-2.5 2.5H7v2.5L3.5 17 7 13.5V16h10.5a.5.5 0 0 0 .5-.5V13z",
  repeatOne:
    "M4 11V8.5A2.5 2.5 0 0 1 6.5 6H17V3.5L20.5 7 17 10.5V8H6.5a.5.5 0 0 0-.5.5V11zM20 13v2.5a2.5 2.5 0 0 1-2.5 2.5H7v2.5L3.5 17 7 13.5V16h10.5a.5.5 0 0 0 .5-.5V13zM11 9.5h2v5h-2z",
  volume: "M4 9h4l5-4v14l-5-4H4zM15.5 8.5a5 5 0 0 1 0 7l-1.4-1.4a3 3 0 0 0 0-4.2z",
  queue: "M4 6h12v2H4zM4 11h12v2H4zM4 16h8v2H4zM16 15l5 3-5 3z",
  close: "M6.4 5 12 10.6 17.6 5 19 6.4 13.4 12l5.6 5.6-1.4 1.4-5.6-5.6L6.4 19 5 17.6l5.6-5.6L5 6.4z",
  clock: "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zm0 2a7 7 0 1 1 0 14 7 7 0 0 1 0-14zM11 7h2v4.4l3.2 1.9-1 1.7-4.2-2.5z",
  more: "M5 10.25a1.75 1.75 0 1 0 0 3.5 1.75 1.75 0 0 0 0-3.5zM12 10.25a1.75 1.75 0 1 0 0 3.5 1.75 1.75 0 0 0 0-3.5zM19 10.25a1.75 1.75 0 1 0 0 3.5 1.75 1.75 0 0 0 0-3.5z",
  disc: "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zm0 5.5a3.5 3.5 0 1 1 0 7 3.5 3.5 0 0 1 0-7zm0 2.25a1.25 1.25 0 1 0 0 2.5 1.25 1.25 0 0 0 0-2.5z",
  note: "M11 4h8v3.5h-6V17a3.5 3.5 0 1 1-2-3.16z",
  folder:
    "M3 6.5A1.5 1.5 0 0 1 4.5 5H9l2 2h8.5A1.5 1.5 0 0 1 21 8.5v9a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 17.5zM11 10v2H9v2h2v2h2v-2h2v-2h-2v-2z",
  library: "M4 4h3v16H4zM9 4h3v16H9zM14.2 4.6l2.9-.8 4.1 15.4-2.9.8z",
  warning: "M12 2.5 1.5 21h21zM11 9h2v6h-2zm0 7.5h2v2h-2z",
  bars: "M5 10h3v9H5zM10.5 5h3v14h-3zM16 13h3v6h-3z",
} as const;

export type IconName = keyof typeof PATHS;

export function Icon({ name }: { name: IconName }) {
  return (
    <svg className="icon" viewBox="0 0 24 24" aria-hidden="true" focusable="false">
      <path d={PATHS[name]} fillRule="evenodd" />
    </svg>
  );
}
