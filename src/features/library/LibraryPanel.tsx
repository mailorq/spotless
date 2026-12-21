// SPDX-License-Identifier: GPL-3.0-or-later
import { useEffect, useMemo, useState } from "react";
import { useT } from "../../i18n";
import { useBrowseStore } from "../../state/browse";
import { useAlbums, useArtists } from "../../state/library";
import { Cover, initialOf } from "../../ui/Cover";
import { remToPx, useVirtualRows } from "../../ui/useVirtualRows";
import { isOption, isSelected, type PanelRow, panelRows, rowKey } from "./panelRows";

const OPTION_REM = 4;
const HEADING_REM = 2.5;
const DIVIDER_REM = 1;

interface LibraryPanelProps {
  /** Covers only, without titles; the names stay available to assistive technology and as tooltips. */
  collapsed: boolean;
  /** Called after a view opens, so a sliding panel can close. */
  onNavigate?: () => void;
}

export function LibraryPanel({ collapsed, onNavigate }: LibraryPanelProps) {
  const { t, locale } = useT();
  const albums = useAlbums();
  const artists = useArtists();
  const view = useBrowseStore((store) => store.view);
  const open = useBrowseStore((store) => store.open);
  const [rem] = useState(() => remToPx(1));
  const rows = useMemo(() => panelRows(albums, artists), [albums, artists]);
  // Position of each option among the options, for `aria-posinset`.
  const positions = useMemo(() => {
    const map = new Map<PanelRow, number>();
    rows.filter(isOption).forEach((row, index) => map.set(row, index + 1));
    return map;
  }, [rows]);
  const complete = albums.complete && artists.complete;

  const focusable = (index: number) => {
    const row = rows[index];
    return row !== undefined && isOption(row);
  };
  const { scrollRef, virtualizer, active, setActive, onKeyDown } = useVirtualRows({
    count: rows.length,
    estimateSize: (index) => {
      const kind = rows[index]?.kind;
      if (kind === "heading") return (collapsed ? DIVIDER_REM : HEADING_REM) * rem;
      if (kind === "pending") return HEADING_REM * rem;
      return OPTION_REM * rem;
    },
    getItemKey: (index) => {
      const row = rows[index];
      return row ? rowKey(row) : index;
    },
    focusable,
  });

  useEffect(() => {
    virtualizer.measure();
  }, [collapsed, virtualizer]);

  const end = virtualizer.range?.endIndex ?? 0;
  useEffect(() => {
    if (end < rows.length - 4) return;
    const next = !albums.complete ? albums : artists;
    if (!next.complete && !next.loading && next.error === null) {
      void next.loadMore();
    }
  }, [end, rows.length, albums, artists]);

  const activate = (row: PanelRow) => {
    switch (row.kind) {
      case "all":
        open({ kind: "all" });
        break;
      case "album":
        open({ kind: "album", album: row.album });
        break;
      case "artist":
        open({ kind: "artist", artist: row.artist });
        break;
      case "pending":
        void (row.list === "albums" ? albums : artists).loadMore();
        return;
      default:
        return;
    }
    onNavigate?.();
  };

  const describe = (row: PanelRow): { title: string; caption: string } => {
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
  };

  return (
    <div className={collapsed ? "panel panel--collapsed" : "panel"}>
      <h2 id="panel-title" className={collapsed ? "visually-hidden" : "panel__title"}>
        {t("nav.library")}
      </h2>
      <div
        ref={scrollRef}
        className="panel__list"
        role="listbox"
        aria-labelledby="panel-title"
        aria-busy={albums.loading || artists.loading}
        onKeyDown={onKeyDown}
      >
        <div className="virtual" style={{ height: virtualizer.getTotalSize() }}>
          {virtualizer.getVirtualItems().map((item) => {
            const row = rows[item.index];
            if (!row) return null;
            const style = { transform: `translateY(${item.start}px)`, height: item.size };
            if (row.kind === "heading") {
              return (
                <div key={item.key} className="panel__heading" style={style} role="presentation" aria-hidden="true">
                  {!collapsed && (row.list === "albums" ? t("nav.albums") : t("nav.artists"))}
                </div>
              );
            }
            if (row.kind === "pending" && !row.failed) {
              return (
                <div key={item.key} className="panel__pending" style={style} role="presentation">
                  {!collapsed && t("nav.loading")}
                </div>
              );
            }
            const selected = isSelected(row, view);
            const { title, caption } = describe(row);
            return (
              <div
                key={item.key}
                role="option"
                data-index={item.index}
                aria-label={row.kind === "pending" ? t("nav.failed") : `${title}, ${caption}`}
                aria-selected={selected}
                aria-posinset={positions.get(row)}
                aria-setsize={complete ? positions.size : -1}
                tabIndex={item.index === active ? 0 : -1}
                className={selected ? "card card--selected" : "card"}
                style={style}
                title={collapsed ? `${title}\n${caption}` : undefined}
                onFocus={() => setActive(item.index)}
                onClick={() => activate(row)}
                onKeyDown={(event) => {
                  if (event.key === "Enter" || event.key === " ") {
                    event.preventDefault();
                    activate(row);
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
          })}
        </div>
      </div>
    </div>
  );
}
