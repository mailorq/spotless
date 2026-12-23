// SPDX-License-Identifier: GPL-3.0-or-later
import type { MessageKey } from "../../i18n/messages";
import type { Group } from "../../ipc/library";
import { Cover, type CoverSize } from "../../ui/Cover";

export const GROUP_TITLE: Record<Group, MessageKey> = {
  noAlbum: "library.noAlbum",
  noArtist: "track.unknownArtist",
};

/** Tracks without an album or an artist share no picture: a note stands for them, or a person in the round of an artist. */
export function GroupCover({ group, size }: { group: Group; size: CoverSize }) {
  if (group === "noAlbum") return <Cover seed={group} size={size} glyph="note" />;
  return <Cover seed={group} size={size} round glyph="person" />;
}
