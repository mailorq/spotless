// SPDX-License-Identifier: GPL-3.0-or-later
import { translate, useT } from "../../i18n";
import type { Locale, MessageKey } from "../../i18n/messages";
import { player, type TrackSummary } from "../../ipc/player";
import { type LibraryProblem, useLibraryStore } from "../../state/library";
import { Icon } from "../../ui/Icon";
import { formatTime } from "../player/time";

/** The real codec and quality of the stored file, never a label derived from the source. */
export function formatQuality(track: TrackSummary, locale: Locale): string {
  const number = new Intl.NumberFormat(locale, { maximumFractionDigits: 1 });
  const parts = [track.codec.toUpperCase()];
  if (track.bitrateKbps !== null && !track.lossless) {
    parts.push(translate(locale, "format.kbps", { value: number.format(track.bitrateKbps) }));
  }
  if (track.sampleRateHz !== null) {
    parts.push(translate(locale, "format.khz", { value: number.format(track.sampleRateHz / 1000) }));
  }
  return parts.join(" ");
}

const UNAVAILABLE_MESSAGE: Record<LibraryProblem, MessageKey> = {
  locked: "library.locked",
  tooNew: "library.tooNew",
  other: "library.unavailable",
};

export function TrackList() {
  const { t, locale } = useT();
  const status = useLibraryStore((store) => store.status);
  const problem = useLibraryStore((store) => store.problem);
  const tracks = useLibraryStore((store) => store.tracks);

  if (status === "loading") {
    return <p className="empty-state">{t("library.loading")}</p>;
  }
  if (status === "unavailable") {
    return (
      <p className="empty-state error-text" role="alert">
        {t(UNAVAILABLE_MESSAGE[problem ?? "other"])}
      </p>
    );
  }
  if (tracks.length === 0) {
    return (
      <div className="empty-state">
        <h3>{t("library.empty")}</h3>
        <p>{t("library.emptyHint")}</p>
      </div>
    );
  }

  const play = (index: number) => {
    player
      .playTracks(
        tracks.map((track) => track.id),
        index,
      )
      .catch(() => {});
  };

  return (
    <table className="tracks">
      <thead>
        <tr>
          <th scope="col">
            <span className="visually-hidden">{t("player.play")}</span>
          </th>
          <th scope="col">{t("library.column.title")}</th>
          <th scope="col">{t("library.column.artist")}</th>
          <th scope="col">{t("library.column.album")}</th>
          <th scope="col">{t("library.column.format")}</th>
          <th scope="col">{t("library.column.duration")}</th>
        </tr>
      </thead>
      <tbody>
        {tracks.map((track, index) => (
          <tr key={track.id} onDoubleClick={() => play(index)}>
            <td>
              <button
                type="button"
                className="icon-button"
                aria-label={t("library.play", { title: track.title })}
                onClick={() => play(index)}
              >
                <Icon name="play" />
              </button>
            </td>
            <td>{track.title}</td>
            <td>{track.artists.length > 0 ? track.artists.join(", ") : t("track.unknownArtist")}</td>
            <td>{track.album ?? ""}</td>
            <td className="tracks__quality">{formatQuality(track, locale)}</td>
            <td className="tracks__duration">{formatTime(track.durationMs)}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}
