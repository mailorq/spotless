// SPDX-License-Identifier: GPL-3.0-or-later
import { useT } from "../../i18n";
import type { PlaylistCard } from "../../ipc/playlists";
import { usePlaylistDialogs } from "../../state/playlistDialogs";
import { Menu } from "../../ui/Menu";

interface PlaylistMenuProps {
  playlist: PlaylistCard;
  /** Where the menu was opened, which is where the focus belongs after a deletion. */
  from: "panel" | "view";
  x: number;
  y: number;
  onClose: (restoreFocus: boolean) => void;
}

export function PlaylistMenu({ playlist, from, x, y, onClose }: PlaylistMenuProps) {
  const { t } = useT();
  const openDialog = usePlaylistDialogs((store) => store.open);
  return (
    <Menu
      label={t("menu.label", { title: playlist.name })}
      items={[
        { key: "rename", label: t("menu.rename"), onSelect: () => openDialog({ kind: "rename", playlist }) },
        { key: "delete", label: t("menu.delete"), onSelect: () => openDialog({ kind: "delete", playlist, from }) },
      ]}
      x={x}
      y={y}
      onClose={onClose}
    />
  );
}
