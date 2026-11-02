// SPDX-License-Identifier: GPL-3.0-or-later
import { translate } from "../../i18n";
import type { Locale } from "../../i18n/messages";
import type { TrackSummary } from "../../ipc/library";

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
