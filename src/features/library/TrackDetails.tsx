// SPDX-License-Identifier: GPL-3.0-or-later
import { useEffect, useState } from "react";
import { useT } from "../../i18n";
import { library, type TrackFacts, type TrackSummary } from "../../ipc/library";
import { Cover } from "../../ui/Cover";
import { Dialog } from "../../ui/Dialog";
import { Icon } from "../../ui/Icon";
import { formatSize } from "../import/size";
import { formatTime } from "../player/time";
import { formatQuality } from "./quality";

/** What the row does not know. It stays away when it cannot be read: the rest is worth showing. */
function useFacts(track: string): TrackFacts | null {
  const [facts, setFacts] = useState<TrackFacts | null>(null);
  useEffect(() => {
    let shown = true;
    library.trackFacts(track).then(
      (answer) => {
        if (shown) setFacts(answer);
      },
      () => {},
    );
    return () => {
      shown = false;
    };
  }, [track]);
  return facts;
}

function Facts({ row }: { row: TrackSummary }) {
  const { t, tn, locale } = useT();
  const facts = useFacts(row.id);
  const track = facts?.track ?? row;
  const artists = track.artists.join(", ");

  const known: [string, string | number][] = [[t("details.artists"), artists || t("track.unknownArtist")]];
  if (track.album !== null) {
    known.push([t("details.album"), facts?.year ? `${track.album} • ${facts.year}` : track.album]);
  }
  if (track.discNumber !== null) known.push([t("details.disc"), track.discNumber]);
  if (track.trackNumber !== null) known.push([t("details.track"), track.trackNumber]);
  known.push([t("details.duration"), formatTime(track.durationMs)]);
  known.push([t("details.format"), formatQuality(track, locale)]);
  known.push([t("details.container"), track.container.toUpperCase()]);
  // What comes later goes below, so that nothing above it moves.
  if (facts !== null) {
    const { albumArtist, channels, sizeBytes, addedAtMs } = facts;
    if (channels === 1) known.push([t("details.channels"), t("details.mono")]);
    else if (channels === 2) known.push([t("details.channels"), t("details.stereo")]);
    else if (channels !== null) known.push([t("details.channels"), tn("channels.count", channels)]);
    known.push([t("details.size"), formatSize(sizeBytes, locale)]);
    known.push([t("details.added"), new Intl.DateTimeFormat(locale, { dateStyle: "long" }).format(addedAtMs)]);
    if (albumArtist !== null && albumArtist !== artists) known.push([t("details.albumArtist"), albumArtist]);
  }

  return (
    <div className="details__body">
      <Cover seed={track.albumId ?? track.id} size="view" cover={track.cover} />
      <div className="details__text">
        <p className="details__track">{track.title || t("track.unknownTitle")}</p>
        <dl className="facts">
          {known.map(([name, value]) => (
            <div key={name} className="facts__row">
              <dt>{name}</dt>
              <dd>{value}</dd>
            </div>
          ))}
        </dl>
      </div>
    </div>
  );
}

/** The cover, the tags and the stored file's real format, opened from the track menu. */
export function TrackDetails({ track, onClose }: { track: TrackSummary | null; onClose: () => void }) {
  const { t } = useT();
  return (
    <Dialog open={track !== null} onClose={onClose} labelledBy="details-title" className="details">
      {track && (
        <>
          <div className="dialog__head">
            <h2 id="details-title" className="dialog__title">
              {t("details.title")}
            </h2>
            {/* Above the facts, so it stays under the pointer when more of them arrive. */}
            <button
              type="button"
              className="icon-button"
              aria-label={t("common.close")}
              title={t("common.close")}
              data-autofocus
              onClick={onClose}
            >
              <Icon name="close" />
            </button>
          </div>
          <Facts key={track.id} row={track} />
        </>
      )}
    </Dialog>
  );
}
