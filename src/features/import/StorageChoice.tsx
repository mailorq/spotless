// SPDX-License-Identifier: GPL-3.0-or-later
import { useId } from "react";
import { useT } from "../../i18n";
import type { Storage } from "../../ipc/import";
import { Icon } from "../../ui/Icon";

interface StorageChoiceProps {
  value: Storage;
  onChange: (storage: Storage) => void;
  disabled?: boolean;
  /** A line under the question, such as what the choice applies to. */
  note?: string;
}

/** How the library keeps the audio: the original stream or MP3, with the loss of MP3 spelled out. */
export function StorageChoice({ value, onChange, disabled = false, note }: StorageChoiceProps) {
  const { t } = useT();
  const id = useId();
  const noteId = `${id}-note`;
  const originalLabel = `${id}-original`;
  const originalHint = `${id}-original-hint`;
  const mp3Label = `${id}-mp3`;
  const mp3Hint = `${id}-mp3-hint`;
  const mp3Warning = `${id}-warning`;

  return (
    <fieldset className="choice" disabled={disabled} aria-describedby={note ? noteId : undefined}>
      <legend className="dialog__subtitle">{t("import.storage")}</legend>
      {note && (
        <p id={noteId} className="dialog__note">
          {note}
        </p>
      )}
      <label className="choice__option">
        <input
          type="radio"
          name={`${id}-storage`}
          value="original"
          checked={value === "original"}
          aria-labelledby={originalLabel}
          aria-describedby={originalHint}
          onChange={() => onChange("original")}
        />
        <span className="choice__text">
          <span id={originalLabel} className="choice__label">
            {t("import.storage.original")}
          </span>
          <span id={originalHint} className="choice__hint">
            {t("import.storage.originalHint")}
          </span>
        </span>
      </label>
      <label className="choice__option">
        <input
          type="radio"
          name={`${id}-storage`}
          value="mp3"
          checked={value === "mp3"}
          aria-labelledby={mp3Label}
          aria-describedby={value === "mp3" ? `${mp3Hint} ${mp3Warning}` : mp3Hint}
          onChange={() => onChange("mp3")}
        />
        <span className="choice__text">
          <span id={mp3Label} className="choice__label">
            {t("import.storage.mp3")}
          </span>
          <span id={mp3Hint} className="choice__hint">
            {t("import.storage.mp3Hint")}
          </span>
        </span>
      </label>
      {value === "mp3" && (
        <p id={mp3Warning} className="notice notice--warning">
          <Icon name="warning" />
          <span>{t("import.storage.mp3Warning")}</span>
        </p>
      )}
    </fieldset>
  );
}
