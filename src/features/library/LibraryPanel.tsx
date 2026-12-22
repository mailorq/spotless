// SPDX-License-Identifier: GPL-3.0-or-later
import { useCallback, useEffect, useMemo, useState } from "react";
import { useT } from "../../i18n";
import type { MessageKey } from "../../i18n/messages";
import { useBrowseStore } from "../../state/browse";
import type { PlaylistCard } from "../../ipc/playlists";
import { useAlbums, useArtists, useGroups, usePlaylists } from "../../state/library";
import { usePlaylistDialogs } from "../../state/playlistDialogs";
import { Icon } from "../../ui/Icon";
import { remToPx, useVirtualRows } from "../../ui/useVirtualRows";
import { PlaylistMenu } from "../playlists/PlaylistMenu";
import { LibraryCard } from "./LibraryCard";
import { isOption, isSelected, type ListName, type PanelRow, panelRows, rowKey } from "./panelRows";

const OPTION_REM = 4;
const HEADING_REM = 2.5;
const DIVIDER_REM = 1;

const HEADING: Record<ListName, MessageKey> = {
  playlists: "nav.playlists",
  albums: "nav.albums",
  artists: "nav.artists",
};

interface MenuState {
  playlist: PlaylistCard;
  x: number;
  y: number;
}

interface LibraryPanelProps {
  /** Covers only, without titles; the names stay available to assistive technology and as tooltips. */
  collapsed: boolean;
  /** Called after a view opens, so a sliding panel can close. */
  onNavigate?: () => void;
}

export function LibraryPanel({ collapsed, onNavigate }: LibraryPanelProps) {
  const { t } = useT();
  const playlists = usePlaylists();
  const albums = useAlbums();
  const artists = useArtists();
  const counts = useGroups((store) => store.counts);
  const view = useBrowseStore((store) => store.view);
  const open = useBrowseStore((store) => store.open);
  const openDialog = usePlaylistDialogs((store) => store.open);
  const [rem] = useState(() => remToPx(1));
  const [menu, setMenu] = useState<MenuState | null>(null);
  const lists = useMemo(() => ({ playlists, albums, artists }), [playlists, albums, artists]);
  const rows = useMemo(() => panelRows(lists, counts), [lists, counts]);
  // Position of each option among the options, for `aria-posinset`.
  const positions = useMemo(() => {
    const map = new Map<PanelRow, number>();
    rows.filter(isOption).forEach((row, index) => map.set(row, index + 1));
    return map;
  }, [rows]);
  const complete = playlists.complete && albums.complete && artists.complete;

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
    const next = [lists.playlists, lists.albums, lists.artists].find((list) => !list.complete);
    if (next && !next.loading && next.error === null) void next.loadMore();
  }, [end, rows.length, lists]);

  const activate = (row: PanelRow) => {
    switch (row.kind) {
      case "all":
        open({ kind: "all" });
        break;
      case "playlist":
        open({ kind: "playlist", playlist: row.playlist });
        break;
      case "album":
        open({ kind: "album", album: row.album });
        break;
      case "artist":
        open({ kind: "artist", artist: row.artist });
        break;
      case "group":
        open({ kind: row.group, trackCount: row.trackCount });
        break;
      case "pending":
        void lists[row.list].loadMore();
        return;
      default:
        return;
    }
    onNavigate?.();
  };

  const openMenu = (playlist: PlaylistCard, index: number, x: number, y: number) => {
    setActive(index);
    setMenu({ playlist, x, y });
  };
  const closeMenu = useCallback(
    (restoreFocus: boolean) => {
      setMenu(null);
      if (restoreFocus) scrollRef.current?.querySelector<HTMLElement>(`[data-index="${active}"]`)?.focus();
    },
    [active, scrollRef],
  );

  return (
    <div className={collapsed ? "panel panel--collapsed" : "panel"}>
      <div className="panel__head">
        <h2 id="panel-title" className={collapsed ? "visually-hidden" : "panel__title"}>
          {t("nav.library")}
        </h2>
        <button
          type="button"
          className="icon-button"
          aria-label={t("playlist.new")}
          title={t("playlist.new")}
          onClick={() => openDialog({ kind: "create" })}
        >
          <Icon name="plus" />
        </button>
      </div>
      <div
        ref={scrollRef}
        className="panel__list"
        role="listbox"
        aria-labelledby="panel-title"
        aria-busy={playlists.loading || albums.loading || artists.loading}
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
                  {!collapsed && t(HEADING[row.list])}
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
              <LibraryCard
                key={item.key}
                from="panel"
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
                onMenu={openMenu}
              />
            );
          })}
        </div>
      </div>
      {menu && <PlaylistMenu playlist={menu.playlist} from="panel" x={menu.x} y={menu.y} onClose={closeMenu} />}
    </div>
  );
}
