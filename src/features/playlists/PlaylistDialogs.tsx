// SPDX-License-Identifier: GPL-3.0-or-later
import { useEffect } from "react";
import { useT } from "../../i18n";
import { useNoticeStore } from "../../state/notices";
import {
  type DeletedFrom,
  type PlaylistDialog,
  showPlaylist,
  usePlaylistDialogs,
  VIEW_FOCUS,
} from "../../state/playlistDialogs";
import { createPlaylist, deletePlaylist, renamePlaylist } from "../../state/playlists";
import { Dialog } from "../../ui/Dialog";
import { AddToPlaylist } from "./AddToPlaylist";
import { ChangeError } from "./ChangeError";
import { DialogHead, TITLE_ID } from "./DialogHead";
import { NameForm } from "./NameForm";
import { useChange } from "./useChange";

/** The card in the results stays until they are read again, and hands the focus on when it goes. */
const FOCUS_AFTER_DELETE: Record<DeletedFrom, string | undefined> = {
  panel: '#library-panel [role="option"][tabindex="0"]',
  view: VIEW_FOCUS,
  results: undefined,
};

type DialogOf<K extends PlaylistDialog["kind"]> = Extract<PlaylistDialog, { kind: K }>;

function CreatePlaylist({ dialog }: { dialog: DialogOf<"create"> }) {
  const { t } = useT();
  const close = usePlaylistDialogs((store) => store.close);
  const { busy, error, run } = useChange(dialog);
  return (
    <>
      <DialogHead title={t("playlist.new")} />
      <NameForm
        submitLabel={t("playlist.create")}
        cancelLabel={t("common.cancel")}
        busy={busy}
        error={error}
        onCancel={() => close()}
        onSubmit={(name) =>
          void run(
            () => createPlaylist(name, []),
            (playlist, open) => {
              if (!open) return;
              showPlaylist(playlist);
              useNoticeStore.getState().announce(t("playlist.created", { name: playlist.name }));
            },
          )
        }
      />
    </>
  );
}

function RenamePlaylist({ dialog }: { dialog: DialogOf<"rename"> }) {
  const { t } = useT();
  const close = usePlaylistDialogs((store) => store.close);
  const { busy, error, run } = useChange(dialog);
  const { playlist } = dialog;
  return (
    <>
      <DialogHead title={t("playlist.renameTitle")} />
      <NameForm
        initial={playlist.name}
        submitLabel={t("playlist.rename")}
        cancelLabel={t("common.cancel")}
        busy={busy}
        error={error}
        onCancel={() => close()}
        onSubmit={(name) => {
          if (name === playlist.name) {
            close();
            return;
          }
          void run(
            () => renamePlaylist(playlist.id, name),
            (_, open) => {
              if (open) close();
            },
          );
        }}
      />
    </>
  );
}

function DeletePlaylist({ dialog }: { dialog: DialogOf<"delete"> }) {
  const { t } = useT();
  const close = usePlaylistDialogs((store) => store.close);
  const { busy, error, run } = useChange(dialog);
  const { playlist, from } = dialog;
  return (
    <>
      <DialogHead title={t("playlist.deleteTitle", { name: playlist.name })} />
      <ChangeError error={error} />
      <p id="playlist-delete" className="dialog__text">
        {t("playlist.deleteText")}
      </p>
      <div className="dialog__actions">
        <button
          type="button"
          className="button"
          data-autofocus
          aria-describedby="playlist-delete"
          onClick={() => close()}
        >
          {t("common.cancel")}
        </button>
        <button
          type="button"
          className="button button--danger"
          aria-disabled={busy}
          onClick={() =>
            void run(
              () => deletePlaylist(playlist.id),
              (_, open) => {
                if (!open) return;
                close(FOCUS_AFTER_DELETE[from]);
                useNoticeStore.getState().announce(t("playlist.deleted", { name: playlist.name }));
              },
            )
          }
        >
          {t("playlist.deleteConfirm")}
        </button>
      </div>
    </>
  );
}

/** Creates, renames, deletes and fills playlists; the rest of the window opens it by its store. */
export function PlaylistDialogs() {
  const dialog = usePlaylistDialogs((store) => store.dialog);
  const focusAfter = usePlaylistDialogs((store) => store.focusAfter);
  const close = usePlaylistDialogs((store) => store.close);

  // Runs after the dialog itself has closed and tried to give the focus back.
  useEffect(() => {
    if (focusAfter === null) return;
    const target = document.querySelector<HTMLElement>(focusAfter);
    target?.focus();
    // The library panel of a narrow window can be closed by now.
    if (document.activeElement !== target) document.querySelector<HTMLElement>(VIEW_FOCUS)?.focus();
    usePlaylistDialogs.setState({ focusAfter: null });
  }, [focusAfter]);

  return (
    <Dialog open={dialog !== null} onClose={close} labelledBy={TITLE_ID} className="playlist-dialog">
      {dialog?.kind === "create" && <CreatePlaylist dialog={dialog} />}
      {dialog?.kind === "rename" && <RenamePlaylist dialog={dialog} />}
      {dialog?.kind === "delete" && <DeletePlaylist dialog={dialog} />}
      {dialog?.kind === "add" && <AddToPlaylist dialog={dialog} />}
    </Dialog>
  );
}
