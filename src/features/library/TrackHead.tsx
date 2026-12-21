// SPDX-License-Identifier: GPL-3.0-or-later
import { useT } from "../../i18n";
import { Icon } from "../../ui/Icon";
import { SelectionCount } from "./SelectionCount";

/** The column headings, with the number of selected rows between them. */
export function TrackHead({ showNumber }: { showNumber: boolean }) {
  const { t } = useT();
  return (
    <div role="rowgroup" className="tracks__head">
      <div role="row" aria-rowindex={1} className="tracks__row tracks__row--head">
        {showNumber && (
          <span role="columnheader" className="tracks__number">
            <span aria-hidden="true">#</span>
            <span className="visually-hidden">{t("library.column.number")}</span>
          </span>
        )}
        <span role="columnheader" className="tracks__main">
          {t("library.column.title")}
          <SelectionCount />
        </span>
        <span role="columnheader" className="tracks__end" title={t("library.column.duration")}>
          <Icon name="clock" />
          <span className="visually-hidden">{t("library.column.duration")}</span>
        </span>
      </div>
    </div>
  );
}
