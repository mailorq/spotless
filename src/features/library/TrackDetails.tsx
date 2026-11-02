// SPDX-License-Identifier: GPL-3.0-or-later
import { useT } from "../../i18n";
import type { TrackSummary } from "../../ipc/library";
import { Dialog } from "../../ui/Dialog";
import { formatTime } from "../player/time";
import { formatQuality } from "./quality";

/** The stored file's real format next to the tags, opened from the track menu. */
export function TrackDetails({ track, onClose }: { track: TrackSummary | null; onClose: () => void }) {
  const { t, locale } = useT();
  return (
    <Dialog open={track !== null} onClose={onClose} labelledBy="details-title" className="details">
      {track && (
        <>
          <h2 id="details-title" className="dialog__title">
            {t("details.title")}
          </h2>
          <p className="details__track">{track.title || t("track.unknownTitle")}</p>
          <dl className="facts">
            <dt>{t("details.artists")}</dt>
            <dd>{track.artists.length > 0 ? track.artists.join(", ") : t("track.unknownArtist")}</dd>
            {track.album !== null && (
              <>
                <dt>{t("details.album")}</dt>
                <dd>{track.album}</dd>
              </>
            )}
            {track.discNumber !== null && (
              <>
                <dt>{t("details.disc")}</dt>
                <dd>{track.discNumber}</dd>
              </>
            )}
            {track.trackNumber !== null && (
              <>
                <dt>{t("details.track")}</dt>
                <dd>{track.trackNumber}</dd>
              </>
            )}
            <dt>{t("details.duration")}</dt>
            <dd>{formatTime(track.durationMs)}</dd>
            <dt>{t("details.format")}</dt>
            <dd>{formatQuality(track, locale)}</dd>
            <dt>{t("details.container")}</dt>
            <dd>{track.container.toUpperCase()}</dd>
          </dl>
          <div className="dialog__actions">
            <button type="button" className="button button--primary" data-autofocus onClick={onClose}>
              {t("common.close")}
            </button>
          </div>
        </>
      )}
    </Dialog>
  );
}
