// SPDX-License-Identifier: GPL-3.0-or-later
import { useCallback, useEffect, useMemo, useState } from "react";
import { useT } from "../../i18n";
import { useBrowseStore } from "../../state/browse";
import { useAlbums, useArtists } from "../../state/library";
import { remToPx, useVirtualRows } from "../../ui/useVirtualRows";
import { PanelOption } from "./PanelOption";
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
  const { t } = useT();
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

  // The virtualizer measures every row again when these change.
  const estimateSize = useCallback(
    (index: number) => {
      const kind = rows[index]?.kind;
      if (kind === "heading") return (collapsed ? DIVIDER_REM : HEADING_REM) * rem;
      if (kind === "pending") return HEADING_REM * rem;
      return OPTION_REM * rem;
    },
    [rows, collapsed, rem],
  );
  const getItemKey = useCallback(
    (index: number) => {
      const row = rows[index];
      return row ? rowKey(row) : index;
    },
    [rows],
  );
  const focusable = (index: number) => {
    const row = rows[index];
    return row !== undefined && isOption(row);
  };
  const { scrollRef, virtualizer, active, setActive, onKeyDown } = useVirtualRows({
    count: rows.length,
    estimateSize,
    getItemKey,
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
            return (
              <PanelOption
                key={item.key}
                row={row}
                index={item.index}
                selected={isSelected(row, view)}
                collapsed={collapsed}
                position={positions.get(row)}
                setSize={complete ? positions.size : -1}
                tabStop={item.index === active}
                style={style}
                onFocus={setActive}
                onActivate={activate}
              />
            );
          })}
        </div>
      </div>
    </div>
  );
}
