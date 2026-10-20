// SPDX-License-Identifier: GPL-3.0-or-later
import { useT } from "../../i18n";
import { player, type TrackSummary } from "../../ipc/player";
import { useLibraryStore } from "../../state/library";
import { Icon } from "../../ui/Icon";
import { formatTime } from "../player/time";

/** The real codec and quality of the stored file, never a label derived from the source. */
export function formatQuality(track: TrackSummary): string {
  const parts = [track.codec.toUpperCase()];
  if (track.bitrateKbps !== null && !track.lossless) {
    parts.push(`${track.bitrateKbps} kbps`);
  }
  if (track.sampleRateHz !== null) {
    parts.push(`${(track.sampleRateHz / 1000).toLocaleString("en-US", { maximumFractionDigits: 1 })} kHz`);
  }
  return parts.join(" ");
}

export function TrackList() {
  const { t } = useT();
  const status = useLibraryStore((store) => store.status);
  const tracks = useLibraryStore((store) => store.tracks);

  if (status === "loading") {
    return <p className="empty-state">{t("library.loading")}</p>;
  }
  if (status === "unavailable") {
    return (
      <p className="empty-state error-text" role="alert">
        {t("library.unavailable")}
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
            <td className="tracks__quality">{formatQuality(track)}</td>
            <td className="tracks__duration">{formatTime(track.durationMs)}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}
