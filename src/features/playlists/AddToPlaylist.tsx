// SPDX-License-Identifier: GPL-3.0-or-later
import { useState } from "react";
import { useT } from "../../i18n";
import type { OnDuplicates, PlaylistCard } from "../../ipc/playlists";
import { usePlaylists } from "../../state/library";
import { useNoticeStore } from "../../state/notices";
import { type PlaylistDialog, usePlaylistDialogs } from "../../state/playlistDialogs";
import { addToPlaylist, createPlaylist } from "../../state/playlists";
import { ChangeError } from "./ChangeError";
import { DialogHead } from "./DialogHead";
import { DuplicateQuestion } from "./DuplicateQuestion";
import { NameForm } from "./NameForm";
import { PlaylistPicker } from "./PlaylistPicker";
import { useChange } from "./useChange";

type Step =
  | { kind: "pick" }
  | { kind: "new" }
  | { kind: "duplicates"; playlist: PlaylistCard; duplicates: number };

/** Puts tracks into a playlist or into a new one; the open view stays as it is. */
export function AddToPlaylist({ dialog }: { dialog: Extract<PlaylistDialog, { kind: "add" }> }) {
  const { t, tn } = useT();
  const close = usePlaylistDialogs((store) => store.close);
  const say = useNoticeStore((store) => store.say);
  const none = usePlaylists((store) => store.complete && store.items.length === 0);
  const { busy, error, run, clearError } = useChange(dialog);
  const { trackIds } = dialog;
  // Without a playlist to choose there is only the form.
  const [step, setStep] = useState<Step>({ kind: none ? "new" : "pick" });
  if (none && step.kind === "pick" && !busy) setStep({ kind: "new" });

  const goTo = (next: Step) => {
    clearError();
    setStep(next);
  };
  const finish = (name: string, added: number) => {
    say(added > 0 ? tn("playlist.added", added, { name }) : t("playlist.addedNone", { name }));
  };
  const add = (playlist: PlaylistCard, onDuplicates: OnDuplicates) =>
    run(
      async () => {
        try {
          return await addToPlaylist(playlist.id, trackIds, onDuplicates);
        } catch (reason) {
          setStep({ kind: "pick" });
          throw reason;
        }
      },
      ({ added, duplicates }, open) => {
        if (onDuplicates === "ask" && duplicates > 0) {
          if (open) setStep({ kind: "duplicates", playlist, duplicates });
          return;
        }
        finish(playlist.name, added);
        if (open) close();
      },
    );
  const create = (name: string) =>
    run(
      () => createPlaylist(name, trackIds),
      (playlist, open) => {
        finish(playlist.name, playlist.trackCount);
        if (open) close();
      },
    );

  return (
    <>
      <DialogHead title={step.kind === "new" ? t("playlist.new") : t("playlist.add")} />
      {step.kind === "new" ? (
        <>
          <p className="dialog__note">{tn("playlist.newWith", trackIds.length)}</p>
          <NameForm
            submitLabel={t("playlist.create")}
            cancelLabel={none ? t("common.cancel") : t("playlist.back")}
            busy={busy}
            error={error}
            onSubmit={(name) => void create(name)}
            onCancel={() => (none ? close() : goTo({ kind: "pick" }))}
          />
        </>
      ) : (
        <ChangeError error={error} />
      )}
      {step.kind === "pick" && (
        <PlaylistPicker
          busy={busy}
          onPick={(playlist) => void add(playlist, "ask")}
          onNew={() => goTo({ kind: "new" })}
        />
      )}
      {step.kind === "duplicates" && (
        <DuplicateQuestion
          name={step.playlist.name}
          total={trackIds.length}
          duplicates={step.duplicates}
          busy={busy}
          onAnswer={(answer) => void add(step.playlist, answer)}
          onCancel={() => close()}
        />
      )}
    </>
  );
}
