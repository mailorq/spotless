// SPDX-License-Identifier: GPL-3.0-or-later
import { useT } from "../../i18n";
import { actionError } from "../../i18n/errors";
import type { CommandError } from "../../ipc/invoke";
import { Icon } from "../../ui/Icon";

export function ChangeError({ error }: { error: CommandError | null }) {
  const { t } = useT();
  if (error === null) return null;
  return (
    <div className="notice notice--error" role="alert">
      <Icon name="warning" />
      <p>{t(actionError(error))}</p>
    </div>
  );
}
