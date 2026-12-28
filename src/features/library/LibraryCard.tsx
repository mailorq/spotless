// SPDX-License-Identifier: GPL-3.0-or-later
import type { CSSProperties, KeyboardEvent } from "react";
import { useT } from "../../i18n";
import type { PlaylistCard } from "../../ipc/playlists";
import { type DeletedFrom, usePlaylistDialogs } from "../../state/playlistDialogs";
import { Cover, initialOf } from "../../ui/Cover";
import { GROUP_TITLE, GroupCover } from "./GroupCover";
import type { PanelRow } from "./panelRows";

interface LibraryCardProps {
  row: PanelRow;
  index: number;
  selected: boolean;
  /** The cover only; the name stays available to assistive technology and as a tooltip. */
  collapsed?: boolean;
  /** Where the card is, which is where the focus goes after its playlist is deleted. */
  from: DeletedFrom;
  /** Place among the options, and their number or -1 while it is not known. */
  position: number | undefined;
  setSize: number;
  tabStop: boolean;
  style?: CSSProperties;
  onFocus: (index: number) => void;
  onActivate: (row: PanelRow) => void;
  onMenu: (playlist: PlaylistCard, index: number, x: number, y: number) => void;
}

function useDescription(row: PanelRow): { title: string; caption: string } {
  const { t, tn } = useT();
  switch (row.kind) {
    case "albums":
      return {
        title: t("nav.albums"),
        caption: row.albumCount === null ? t("nav.allTracksCaption") : tn("albums.count", row.albumCount),
      };
    case "all":
      return { title: t("nav.allTracks"), caption: t("nav.allTracksCaption") };
    case "playlist":
      return { title: row.playlist.name, caption: t("card.playlist") };
    case "album":
      return {
        title: row.album.title,
        caption: row.album.artist ? t("card.albumBy", { artist: row.album.artist }) : t("card.album"),
      };
    case "artist":
      return { title: row.artist.name, caption: t("card.artist") };
    case "group":
      return { title: t(GROUP_TITLE[row.group]), caption: tn("tracks.count", row.trackCount) };
    case "pending":
      return { title: "", caption: t(row.failed ? "nav.failed" : "nav.loading") };
    default:
      return { title: "", caption: "" };
  }
}

/** A playlist, an album, an artist or a group of tracks to open, or the end of a list that is not loaded. */
export function LibraryCard({
  row,
  index,
  selected,
  collapsed = false,
  from,
  position,
  setSize,
  tabStop,
  style,
  onFocus,
  onActivate,
  onMenu,
}: LibraryCardProps) {
  const { locale } = useT();
  const { title, caption } = useDescription(row);
  const openDialog = usePlaylistDialogs((store) => store.open);
  const playlist = row.kind === "playlist" ? row.playlist : null;

  const onPlaylistKey = (event: KeyboardEvent<HTMLElement>, target: PlaylistCard) => {
    if (event.key === "F2") {
      openDialog({ kind: "rename", playlist: target });
    } else if (event.key === "Delete") {
      openDialog({ kind: "delete", playlist: target, from });
    } else if (event.key === "ContextMenu" || (event.key === "F10" && event.shiftKey)) {
      const rect = event.currentTarget.getBoundingClientRect();
      onMenu(target, index, rect.left + rect.width / 2, rect.top + rect.height / 2);
    } else {
      return;
    }
    event.preventDefault();
  };
  return (
    <div
      role="option"
      data-index={index}
      aria-label={title === "" ? caption : `${title}, ${caption}`}
      aria-selected={selected}
      aria-posinset={position}
      aria-setsize={setSize}
      aria-keyshortcuts={playlist ? "F2 Delete" : undefined}
      tabIndex={tabStop ? 0 : -1}
      className={selected ? "card card--selected" : "card"}
      style={style}
      title={collapsed ? `${title}\n${caption}`.trim() : undefined}
      onFocus={() => onFocus(index)}
      onClick={() => onActivate(row)}
      onKeyDown={(event) => {
        if (event.key === "Enter" || event.key === " ") {
          event.preventDefault();
          onActivate(row);
        } else if (playlist) {
          onPlaylistKey(event, playlist);
        }
      }}
      onContextMenu={(event) => {
        if (!playlist) return;
        event.preventDefault();
        onMenu(playlist, index, event.clientX, event.clientY);
      }}
    >
      {row.kind === "albums" && <Cover seed="albums" size="card" glyph="wall" accent />}
      {row.kind === "all" && <Cover seed="all" size="card" glyph="note" accent />}
      {row.kind === "playlist" && (
        <Cover seed={row.playlist.id} size="card" cover={row.playlist.cover} glyph="playlist" />
      )}
      {row.kind === "album" && <Cover seed={row.album.id} size="card" cover={row.album.cover} />}
      {row.kind === "artist" && (
        <Cover seed={row.artist.id} size="card" round letter={initialOf(row.artist.name, locale)} />
      )}
      {row.kind === "group" && <GroupCover group={row.group} size="card" />}
      {row.kind === "pending" && row.failed && <span className="card__retry" aria-hidden="true" />}
      <span className={collapsed ? "visually-hidden" : "card__text"}>
        {row.kind === "pending" ? (
          <span className="card__caption">{caption}</span>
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
