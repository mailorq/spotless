// SPDX-License-Identifier: GPL-3.0-or-later
import type { CSSProperties } from "react";
import { useT } from "../../i18n";
import { Cover, initialOf } from "../../ui/Cover";
import type { PanelRow } from "./panelRows";

interface PanelOptionProps {
  row: PanelRow;
  index: number;
  selected: boolean;
  collapsed: boolean;
  /** Place among the options, and their number or -1 while it is not known. */
  position: number | undefined;
  setSize: number;
  tabStop: boolean;
  style: CSSProperties;
  onFocus: (index: number) => void;
  onActivate: (row: PanelRow) => void;
}

function useDescription(row: PanelRow): { title: string; caption: string } {
  const { t } = useT();
  switch (row.kind) {
    case "all":
      return { title: t("nav.allTracks"), caption: t("nav.allTracksCaption") };
    case "album":
      return {
        title: row.album.title,
        caption: row.album.artist ? t("card.albumBy", { artist: row.album.artist }) : t("card.album"),
      };
    case "artist":
      return { title: row.artist.name, caption: t("card.artist") };
    default:
      return { title: "", caption: "" };
  }
}

/** A card of the library panel, or the offer to load a list again. */
export function PanelOption({
  row,
  index,
  selected,
  collapsed,
  position,
  setSize,
  tabStop,
  style,
  onFocus,
  onActivate,
}: PanelOptionProps) {
  const { t, locale } = useT();
  const { title, caption } = useDescription(row);
  return (
    <div
      role="option"
      data-index={index}
      aria-label={row.kind === "pending" ? t("nav.failed") : `${title}, ${caption}`}
      aria-selected={selected}
      aria-posinset={position}
      aria-setsize={setSize}
      tabIndex={tabStop ? 0 : -1}
      className={selected ? "card card--selected" : "card"}
      style={style}
      title={collapsed ? `${title}\n${caption}` : undefined}
      onFocus={() => onFocus(index)}
      onClick={() => onActivate(row)}
      onKeyDown={(event) => {
        if (event.key === "Enter" || event.key === " ") {
          event.preventDefault();
          onActivate(row);
        }
      }}
    >
      {row.kind === "all" && <Cover seed="all" size="card" glyph="note" accent />}
      {row.kind === "album" && <Cover seed={row.album.id} size="card" />}
      {row.kind === "artist" && (
        <Cover seed={row.artist.id} size="card" round letter={initialOf(row.artist.name, locale)} />
      )}
      {row.kind === "pending" && <span className="card__retry" aria-hidden="true" />}
      <span className={collapsed ? "visually-hidden" : "card__text"}>
        {row.kind === "pending" ? (
          <span className="card__caption">{t("nav.failed")}</span>
        ) : (
          <>
            <span className="card__title">{title}</span>
            <span className="card__caption">{caption}</span>
          </>
        )}
      </span>
    </div>
  );
}
