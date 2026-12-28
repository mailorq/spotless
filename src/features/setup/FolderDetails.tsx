// SPDX-License-Identifier: GPL-3.0-or-later
import { useT } from "../../i18n";
import { Icon } from "../../ui/Icon";
import { formatSize } from "../import/size";

interface FolderDetailsProps {
  path: string;
  availableBytes?: number | null;
  /** A library is in the folder already. */
  existing?: boolean;
  lowSpace?: boolean;
  /** Announces a change of the folder, such as one picked in the system dialog. */
  live?: boolean;
}

/** Where a library is or would go, with the free space of its drive and what to know about it. */
export function FolderDetails({ path, availableBytes = null, existing = false, lowSpace = false, live = false }: FolderDetailsProps) {
  const { t, locale } = useT();
  return (
    <div className="place-details" aria-live={live ? "polite" : undefined}>
      <p className="place">
        <Icon name="folderPlain" />
        <span className="place__text">
          {/* The whole path stays visible and selectable; long ones wrap at any character. */}
          <span className="place__path">{path}</span>
          {availableBytes !== null && (
            <span className="place__free">{t("setup.free", { size: formatSize(availableBytes, locale) })}</span>
          )}
        </span>
      </p>
      {existing && (
        <p className="notice notice--info">
          <Icon name="library" />
          <span>{t("setup.existing")}</span>
        </p>
      )}
      {lowSpace && (
        <p className="notice notice--warning">
          <Icon name="warning" />
          <span>{t("setup.lowSpace")}</span>
        </p>
      )}
    </div>
  );
}
