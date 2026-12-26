// SPDX-License-Identifier: GPL-3.0-or-later
import type { VirtualItem } from "@tanstack/react-virtual";
import type { ReactNode, Ref } from "react";
import { useT } from "../../i18n";
import { usePlayerStore } from "../../state/player";
import { Cover } from "../../ui/Cover";
import { Icon } from "../../ui/Icon";
import type { ListRow } from "./listRows";
import { TrackRow, type TrackRowProps } from "./TrackRow";

interface TrackRowsProps
  extends Pick<TrackRowProps, "albumArtist" | "onPlay" | "onToggle" | "onMenu" | "onFocusRow"> {
  rows: readonly ListRow[];
  /** The rows near the ones in sight, with their offsets. */
  items: readonly VirtualItem[];
  /** Of all the rows, in pixels. */
  height: number;
  /** How far the offsets of the rows start above them, in pixels. */
  margin: number;
  /** What the number column holds; null when the window is too narrow for it. */
  numbers: "tag" | "position" | null;
  /** The row that takes the tab stop. */
  active: number;
  children?: ReactNode;
  ref?: Ref<HTMLDivElement>;
}

/** The rendered part of a list, in a container as high as the whole of it. */
export function TrackRows({
  rows,
  items,
  height,
  margin,
  numbers,
  active,
  children,
  ref,
  ...forRows
}: TrackRowsProps) {
  const { t } = useT();
  const currentId = usePlayerStore((store) => store.state?.current?.trackId ?? null);
  const playing = usePlayerStore((store) => store.state?.status === "playing");

  const numberOf = ({ entry, position }: Extract<ListRow, { kind: "track" }>) => {
    if (numbers === null) return null;
    return String(numbers === "tag" ? (entry.track.trackNumber ?? "") : position + 1);
  };

  return (
    <div ref={ref} role="rowgroup" className="virtual" style={{ height }}>
      {items.map((item) => {
        const row = rows[item.index];
        if (!row) return null;
        const start = item.start - margin;
        if (row.kind === "track") {
          return (
            <TrackRow
              key={item.key}
              entry={row.entry}
              rowIndex={item.index}
              position={row.position}
              number={numberOf(row)}
              current={row.entry.track.id === currentId}
              playing={playing}
              tabStop={item.index === active}
              start={start}
              size={item.size}
              {...forRows}
            />
          );
        }
        const style = { transform: `translateY(${start}px)`, height: item.size };
        if (row.kind === "disc") {
          return (
            <div key={item.key} role="row" aria-rowindex={item.index + 2} className="tracks__disc" style={style}>
              <span role="rowheader" aria-colspan={numbers === null ? 2 : 3}>
                <Icon name="disc" />
                {t("library.disc", { number: row.disc })}
              </span>
            </div>
          );
        }
        return (
          <div key={item.key} className="tracks__pending" style={style} aria-hidden="true">
            {forRows.albumArtist === undefined && <Cover seed="pending" size="row" />}
            <span className="tracks__skeleton" />
          </div>
        );
      })}
      {children}
    </div>
  );
}
