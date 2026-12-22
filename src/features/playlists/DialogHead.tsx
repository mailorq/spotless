// SPDX-License-Identifier: GPL-3.0-or-later
import { useT } from "../../i18n";
import { usePlaylistDialogs } from "../../state/playlistDialogs";
import { Icon } from "../../ui/Icon";

export const TITLE_ID = "playlist-dialog-title";

export function DialogHead({ title }: { title: string }) {
  const { t } = useT();
  const close = usePlaylistDialogs((store) => store.close);
  return (
    <div className="dialog__head">
      <h2 id={TITLE_ID} className="dialog__title">
        {title}
      </h2>
      <button
        type="button"
        className="icon-button"
        aria-label={t("common.close")}
        title={t("common.close")}
        onClick={() => close()}
      >
        <Icon name="close" />
      </button>
    </div>
  );
}
