// SPDX-License-Identifier: GPL-3.0-or-later
import { useId } from "react";
import { useT } from "../../i18n";
import { actionError } from "../../i18n/errors";
import type { FolderPlaylist, ImportFinished } from "../../ipc/import";
import type { PlaylistCard } from "../../ipc/playlists";
import { useImportStore } from "../../state/import";
import { usePlaylists } from "../../state/library";
import { showPlaylist } from "../../state/playlistDialogs";
import { Icon } from "../../ui/Icon";

/** Asks before the import whether it should end with a playlist. */
export function PlaylistChoice({ folder, disabled }: { folder: string; disabled: boolean }) {
  const { t } = useT();
  const checked = useImportStore((store) => store.playlist);
  const setPlaylist = useImportStore((store) => store.setPlaylist);
  const labelId = useId();
  const hintId = useId();
  return (
    <label className="choice__option">
      <input
        type="checkbox"
        checked={checked}
        disabled={disabled}
        aria-labelledby={labelId}
        aria-describedby={hintId}
        onChange={(event) => setPlaylist(event.target.checked)}
      />
      <span className="choice__text">
        <span id={labelId} className="choice__label">
          {t("import.playlist")}
        </span>
        <span id={hintId} className="choice__hint">
          {t("import.playlistHint", { folder })}
        </span>
      </span>
    </label>
  );
}

function Made({ playlist }: { playlist: PlaylistCard }) {
  const { t, tn } = useT();
  const hide = useImportStore((store) => store.hide);
  // It can have another name or other tracks, or be deleted, by the time the report is read.
  const listed = usePlaylists((store) => store.items.find((item) => item.id === playlist.id));
  const deleted = usePlaylists((store) => store.complete && !store.loading) && listed === undefined;
  if (deleted) return null;
  const current = listed ?? playlist;
  return (
    <div className="notice notice--info">
      <Icon name="playlist" />
      <p>{tn("import.playlistMade", current.trackCount, { name: current.name })}</p>
      <button
        type="button"
        className="button"
        onClick={() => {
          hide();
          showPlaylist(current);
        }}
      >
        {t("import.openPlaylist")}
      </button>
    </div>
  );
}

/** Says what became of the playlist the import was asked to make. */
export function PlaylistOutcome({ made, stopped }: { made: FolderPlaylist; stopped: ImportFinished["stopped"] }) {
  const { t } = useT();
  if (made.state === "created") return <Made playlist={made.playlist} />;
  if (made.state === "failed") {
    return (
      <p className="notice notice--error">
        <Icon name="warning" />
        <span>
          {t("import.playlistFailed")} {t(actionError(made.error))}
        </span>
      </p>
    );
  }
  return (
    <p className="notice notice--warning">
      <Icon name="warning" />
      <span>{t(stopped === null ? "import.playlistEmpty" : "import.playlistStopped")}</span>
    </p>
  );
}
