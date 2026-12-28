// SPDX-License-Identifier: GPL-3.0-or-later
import { useEffect, useMemo } from "react";
import { useT } from "../../i18n";
import type { TrackSummary } from "../../ipc/library";
import { albumOf, type ListedTrack, useBrowseStore, useTrackList, type TrackView } from "../../state/browse";
import { enqueueRows, playRows, playRowsNext } from "../../state/playing";
import { usePlaylistDialogs } from "../../state/playlistDialogs";
import { pickRows, useSelectionStore } from "../../state/selection";
import { Menu, type MenuItem } from "../../ui/Menu";

interface TrackMenuProps {
  view: TrackView;
  x: number;
  y: number;
  /** Plays the whole list from the row, when it is the only one selected. */
  onPlay: (id: string) => void;
  onDetails: (track: TrackSummary) => void;
  onRemove: (rows: ListedTrack[]) => void;
  onClose: (restoreFocus: boolean) => void;
}

/** The actions for the selected rows. It follows the selection, so it never acts on rows that are gone. */
export function TrackMenu({ view, x, y, onPlay, onDetails, onRemove, onClose }: TrackMenuProps) {
  const { t, tn } = useT();
  const openView = useBrowseStore((store) => store.open);
  const openDialog = usePlaylistDialogs((store) => store.open);
  const ids = useSelectionStore((store) => store.ids);
  const items = useTrackList((store) => store.items);
  const rows = useMemo(() => pickRows(items, ids), [items, ids]);
  const first = rows[0];
  const gone = first === undefined;

  useEffect(() => {
    if (gone) onClose(true);
  }, [gone, onClose]);

  if (gone) return null;
  const one = rows.length === 1;
  const entries: MenuItem[] = [
    { key: "play", label: t("menu.play"), onSelect: () => (one ? onPlay(first.id) : void playRows(rows)) },
    { key: "next", label: t("menu.playNext"), onSelect: () => void playRowsNext(rows) },
    { key: "queue", label: t("menu.enqueue"), onSelect: () => void enqueueRows(rows) },
    {
      key: "add",
      label: t("menu.addToPlaylist"),
      onSelect: () => openDialog({ kind: "add", trackIds: rows.map((row) => row.track.id) }),
    },
  ];
  if (view.kind === "playlist") {
    entries.push({ key: "remove", label: t("menu.removeFromPlaylist"), onSelect: () => onRemove(rows) });
  }
  if (one) {
    const album = albumOf(first.track);
    if (album && !(view.kind === "album" && view.album.id === album.id)) {
      const goToAlbum = () => {
        openView({ kind: "album", album });
        // The row leaves the page together with its view.
        document.getElementById("main")?.focus();
      };
      entries.push({ key: "album", label: t("menu.album"), onSelect: goToAlbum });
    }
    entries.push({ key: "details", label: t("menu.details"), onSelect: () => onDetails(first.track) });
  }
  const label = one ? t("menu.label", { title: first.track.title }) : tn("menu.labelMany", rows.length);
  const title = one ? undefined : tn("selection.count", rows.length);
  return <Menu label={label} title={title} items={entries} x={x} y={y} onClose={onClose} />;
}
