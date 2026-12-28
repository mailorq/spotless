// SPDX-License-Identifier: GPL-3.0-or-later
import { useEffect, useRef, useState } from "react";
import { useT } from "../../i18n";
import type { CommandError } from "../../ipc/invoke";
import { MAX_PLAYLIST_NAME } from "../../ipc/playlists";
import { ChangeError } from "./ChangeError";

interface NameFormProps {
  initial?: string;
  submitLabel: string;
  cancelLabel: string;
  busy: boolean;
  error: CommandError | null;
  /** Gets the name without the spaces around it, never an empty one. */
  onSubmit: (name: string) => void;
  onCancel: () => void;
}

/** The one field of a playlist. It keeps its text when the name is refused. */
export function NameForm({ initial = "", submitLabel, cancelLabel, busy, error, onSubmit, onCancel }: NameFormProps) {
  const { t } = useT();
  const input = useRef<HTMLInputElement>(null);
  const [name, setName] = useState(initial);
  const [empty, setEmpty] = useState(false);
  const refused = error === "playlistName";
  const problem = empty ? t("playlist.nameEmpty") : refused ? t("error.playlistName") : null;

  useEffect(() => {
    input.current?.focus();
    input.current?.select();
  }, []);

  return (
    <form
      noValidate
      onSubmit={(event) => {
        event.preventDefault();
        const trimmed = name.trim();
        setEmpty(trimmed === "");
        if (trimmed === "") input.current?.focus();
        else if (!busy) onSubmit(trimmed);
      }}
    >
      {!refused && <ChangeError error={error} />}
      <div className="field">
        <label className="field__label" htmlFor="playlist-name">
          {t("playlist.name")}
        </label>
        <input
          ref={input}
          id="playlist-name"
          className="field__input"
          type="text"
          value={name}
          autoComplete="off"
          aria-invalid={problem !== null}
          aria-describedby={problem === null ? undefined : "playlist-name-problem"}
          onChange={(event) => {
            // Not `maxLength`, which counts an emoji as two characters or more.
            setName([...event.target.value].slice(0, MAX_PLAYLIST_NAME).join(""));
            setEmpty(false);
          }}
        />
        {problem !== null && (
          <p id="playlist-name-problem" className="field__problem error-text" role="alert">
            {problem}
          </p>
        )}
      </div>
      <div className="dialog__actions">
        <button type="button" className="button" onClick={onCancel}>
          {cancelLabel}
        </button>
        <button type="submit" className="button button--primary" aria-disabled={busy}>
          {submitLabel}
        </button>
      </div>
    </form>
  );
}
