// SPDX-License-Identifier: GPL-3.0-or-later
import mark from "../../assets/app-icon.svg";
import { useT } from "../i18n";

/**
 * The mark of the application with its name, or the mark alone for the eye. The window moves by
 * them, so the picture is not dragged out.
 */
export function Brand({ markOnly = false }: { markOnly?: boolean }) {
  const { t } = useT();
  return (
    <>
      <img className="brand__mark" src={mark} alt="" draggable={false} />
      <span className={markOnly ? "visually-hidden" : "brand__name"}>{t("app.title")}</span>
    </>
  );
}
