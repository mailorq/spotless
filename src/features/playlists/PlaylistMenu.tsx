// SPDX-License-Identifier: GPL-3.0-or-later
import { useT } from "../../i18n";
import type { MessageKey } from "../../i18n/messages";
import type { PlaylistCard } from "../../ipc/playlists";
import { usePlaylists } from "../../state/library";
import { useNoticeStore } from "../../state/notices";
import { type DeletedFrom, usePlaylistDialogs } from "../../state/playlistDialogs";
import { choosePlaylistCover, removePlaylistCover, useCoverChange } from "../../state/playlists";
import { Menu, type MenuItem } from "../../ui/Menu";

interface PlaylistMenuProps {
  playlist: PlaylistCard;
  /** Where the menu was opened, which is where the focus belongs after a deletion. */
  from: DeletedFrom;
  x: number;
  y: number;
  onClose: (restoreFocus: boolean) => void;
}

export function PlaylistMenu({ playlist: opened, from, x, y, onClose }: PlaylistMenuProps) {
  const { t } = useT();
  const openDialog = usePlaylistDialogs((store) => store.open);
  const announce = useNoticeStore((store) => store.announce);
  const changing = useCoverChange((store) => store.running);
  // Its cover can change while the menu is open: a picture chosen before may be converted by now.
  const playlist = usePlaylists((store) => store.items.find(({ id }) => id === opened.id)) ?? opened;

  const changeCover = async (change: (id: string) => Promise<PlaylistCard | null>, done: MessageKey) => {
    const changed = await change(playlist.id);
    if (changed) announce(t(done, { name: changed.name }));
  };
  const items: MenuItem[] = [
    { key: "rename", label: t("menu.rename"), onSelect: () => openDialog({ kind: "rename", playlist }) },
    {
      key: "cover",
      label: playlist.ownCover ? t("menu.changeCover") : t("menu.chooseCover"),
      disabled: changing,
      onSelect: () => void changeCover(choosePlaylistCover, "playlist.coverChosen"),
    },
  ];
  if (playlist.ownCover) {
    items.push({
      key: "removeCover",
      label: t("menu.removeCover"),
      disabled: changing,
      onSelect: () => void changeCover(removePlaylistCover, "playlist.coverRemoved"),
    });
  }
  items.push({ key: "delete", label: t("menu.delete"), onSelect: () => openDialog({ kind: "delete", playlist, from }) });
  return <Menu label={t("menu.label", { title: playlist.name })} items={items} x={x} y={y} onClose={onClose} />;
}
