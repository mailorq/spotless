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
} as const;

export type IconName = keyof typeof PATHS;

export function Icon({ name }: { name: IconName }) {
  return (
    <svg className="icon" viewBox="0 0 24 24" aria-hidden="true" focusable="false">
      <path d={PATHS[name]} />
    </svg>
  );
}
