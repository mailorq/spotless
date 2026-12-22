// SPDX-License-Identifier: GPL-3.0-or-later
import { useEffect, useRef } from "react";
import { useT } from "../../i18n";
import type { OnDuplicates } from "../../ipc/playlists";

interface DuplicateQuestionProps {
  name: string;
  /** Tracks chosen, and how many of them the playlist already has. */
  total: number;
  duplicates: number;
  busy: boolean;
  onAnswer: (answer: Exclude<OnDuplicates, "ask">) => void;
  onCancel: () => void;
}

/** Asks before a track goes into a playlist that has it. The answer that adds no copy has the focus. */
export function DuplicateQuestion({ name, total, duplicates, busy, onAnswer, onCancel }: DuplicateQuestionProps) {
  const { t, tn, num } = useT();
  const careful = useRef<HTMLButtonElement>(null);
  const none = duplicates >= total;

  useEffect(() => careful.current?.focus(), []);

  return (
    <>
      <p id="playlist-duplicates" className="dialog__text dialog__text--name">
        {none
          ? tn("playlist.duplicatesAll", total, { name })
          : tn("playlist.duplicatesSome", duplicates, { name, total: num(total) })}
      </p>
      <div className="dialog__actions">
        {!none && (
          <button type="button" className="button" onClick={onCancel}>
            {t("common.cancel")}
          </button>
        )}
        <button type="button" className="button" aria-disabled={busy} onClick={() => onAnswer("add")}>
          {none ? t("playlist.addAgain") : t("playlist.addAll")}
        </button>
        <button
          ref={careful}
          type="button"
          className="button button--primary"
          aria-describedby="playlist-duplicates"
          aria-disabled={busy && !none}
          onClick={() => (none ? onCancel() : onAnswer("skip"))}
        >
          {none ? t("playlist.doNotAdd") : t("playlist.addNew")}
        </button>
      </div>
    </>
  );
}
