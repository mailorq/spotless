// SPDX-License-Identifier: GPL-3.0-or-later
import { useT } from "../../i18n";
import type { TrackSummary } from "../../ipc/library";
import { player } from "../../ipc/player";
import { albumOf, useBrowseStore, type View } from "../../state/browse";
import { Menu, type MenuItem } from "../../ui/Menu";

function ignore() {}

interface TrackMenuProps {
  view: View;
  track: TrackSummary;
  x: number;
  y: number;
  onPlay: () => void;
  onDetails: (track: TrackSummary) => void;
  onClose: (restoreFocus: boolean) => void;
}

export function TrackMenu({ view, track, x, y, onPlay, onDetails, onClose }: TrackMenuProps) {
  const { t } = useT();
  const openView = useBrowseStore((store) => store.open);
  const items: MenuItem[] = [
    { key: "play", label: t("menu.play"), onSelect: onPlay },
    { key: "next", label: t("menu.playNext"), onSelect: () => player.playNext([track.id]).catch(ignore) },
    { key: "queue", label: t("menu.enqueue"), onSelect: () => player.enqueue([track.id]).catch(ignore) },
  ];
  const album = albumOf(track);
  if (album && !(view.kind === "album" && view.album.id === album.id)) {
    items.push({ key: "album", label: t("menu.album"), onSelect: () => openView({ kind: "album", album }) });
  }
  items.push({ key: "details", label: t("menu.details"), onSelect: () => onDetails(track) });
  return <Menu label={t("menu.label", { title: track.title })} items={items} x={x} y={y} onClose={onClose} />;
}
