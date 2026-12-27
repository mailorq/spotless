// SPDX-License-Identifier: GPL-3.0-or-later
import { useEffect, useId, useRef, useState } from "react";
import { THEMES, type Theme, useThemeStore } from "../../app/theme";
import { useT } from "../../i18n";
import { ERROR_MESSAGE } from "../../i18n/errors";
import type { MessageKey } from "../../i18n/messages";
import { openLogFolder } from "../../ipc/log";
import { useImportStore } from "../../state/import";
import { useLocationStore } from "../../state/location";
import { useUpdateStore } from "../../state/updates";
import { Icon } from "../../ui/Icon";
import { StorageChoice } from "../import/StorageChoice";
import { FolderDetails } from "../setup/FolderDetails";
import { PageFailure, UpdateAction } from "../updates/UpdateAction";

const THEME_LABEL: Record<Theme, MessageKey> = {
  system: "settings.theme.system",
  light: "settings.theme.light",
  dark: "settings.theme.dark",
};

export function AppearanceSection() {
  const { t } = useT();
  const id = useId();
  const theme = useThemeStore((store) => store.theme);
  const setTheme = useThemeStore((store) => store.setTheme);

  return (
    <section className="settings__section" aria-labelledby={id}>
      <h3 id={id} className="settings__heading">
        {t("settings.appearance")}
      </h3>
      <label className="settings__row">
        <span>{t("settings.theme")}</span>
        <select value={theme} onChange={(event) => setTheme(event.currentTarget.value as Theme)}>
          {THEMES.map((option) => (
            <option key={option} value={option}>
              {t(THEME_LABEL[option])}
            </option>
          ))}
        </select>
      </label>
    </section>
  );
}

/**
 * The folder of the open library and the way to another one. A switch restarts the
 * application, so it is confirmed with the new folder in view.
 */
export function LibrarySection() {
  const { t } = useT();
  const id = useId();
  const location = useLocationStore((store) => store.location);
  const offer = useLocationStore((store) => store.offer);
  const busy = useLocationStore((store) => store.busy);
  const error = useLocationStore((store) => store.error);
  const restarting = useLocationStore((store) => store.restarting);
  const choose = useLocationStore((store) => store.choose);
  const confirm = useLocationStore((store) => store.use);
  const reset = useLocationStore((store) => store.reset);
  const change = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLElement>(null);
  const shown = useRef(false);
  const waiting = busy !== null;
  const current = location?.state === "open" ? location : null;
  // The Rust side opens nothing new for the open folder, so there is nothing to restart for.
  const same = offer !== null && current !== null && offer.path === current.path;

  // The button that opened the confirmation goes away, so the focus moves with it and back.
  useEffect(() => {
    const now = offer !== null;
    if (now && !shown.current) panel.current?.focus();
    if (!now && shown.current) change.current?.focus();
    shown.current = now;
  }, [offer]);

  let status = "";
  if (busy === "choosing") status = t("import.choosing");
  else if (restarting) status = t("settings.switch.restarting");

  return (
    <section className="settings__section" aria-labelledby={id}>
      <h3 id={id} className="settings__heading">
        {t("settings.library")}
      </h3>
      {current !== null && <FolderDetails path={current.path} availableBytes={current.availableBytes} />}
      {offer === null ? (
        <button
          ref={change}
          type="button"
          className="button"
          aria-disabled={waiting}
          onClick={() => {
            if (!waiting) void choose();
          }}
        >
          <Icon name="folderPlain" />
          {t("settings.library.change")}
        </button>
      ) : (
        <section
          ref={panel}
          tabIndex={-1}
          className="settings__switch"
          aria-labelledby={`${id}-switch`}
          aria-describedby={`${id}-switch-text`}
          aria-busy={restarting}
        >
          <h4 id={`${id}-switch`} className="dialog__subtitle">
            {t("settings.switch.title")}
          </h4>
          <FolderDetails
            path={offer.path}
            availableBytes={offer.availableBytes}
            existing={offer.existing}
            lowSpace={offer.lowSpace}
          />
          <p id={`${id}-switch-text`} className="dialog__text">
            {t(same ? "settings.switch.same" : "settings.switch.text")}
          </p>
          <div className="dialog__actions">
            <button
              type="button"
              className="button"
              aria-disabled={waiting}
              onClick={() => {
                if (!waiting) reset();
              }}
            >
              {t("common.cancel")}
            </button>
            {!same && (
              <button
                type="button"
                className="button button--primary"
                aria-disabled={waiting}
                onClick={() => {
                  if (!waiting) void confirm();
                }}
              >
                {t("settings.switch.confirm")}
              </button>
            )}
          </div>
        </section>
      )}
      {error !== null && (
        <div className="notice notice--error" role="alert">
          <Icon name="warning" />
          <p>{t(ERROR_MESSAGE[error])}</p>
        </div>
      )}
      <p className="dialog__status settings__status" role="status">
        {status}
      </p>
    </section>
  );
}

export function ImportSection() {
  const { t } = useT();
  const id = useId();
  const storage = useImportStore((store) => store.defaultStorage);
  const setStorage = useImportStore((store) => store.setDefaultStorage);

  return (
    <section className="settings__section" aria-labelledby={id}>
      <h3 id={id} className="settings__heading">
        {t("settings.import")}
      </h3>
      <StorageChoice value={storage} onChange={setStorage} note={t("settings.storage.note")} />
    </section>
  );
}

/** Whether releases are looked for at start, and looking for one now. */
export function UpdatesSection() {
  const { t } = useT();
  const id = useId();
  const atStart = useUpdateStore((store) => store.checkAtStart);
  const setAtStart = useUpdateStore((store) => store.setCheckAtStart);
  const check = useUpdateStore((store) => store.check);
  const release = useUpdateStore((store) => store.release);
  const checkNow = useUpdateStore((store) => store.checkNow);
  const checking = check === "checking";
  // A known release is not offered while it is asked for anew, or after that failed.
  const offered = check === "idle" ? release : null;

  let status = "";
  if (checking) status = t("update.checking");
  else if (check === "upToDate") status = t("update.upToDate");
  else if (offered) status = t("update.available", { version: offered.version });

  return (
    <section className="settings__section" aria-labelledby={id}>
      <h3 id={id} className="settings__heading">
        {t("settings.updates")}
      </h3>
      <label className="settings__row">
        <span>{t("settings.updates.atStart")}</span>
        <input
          type="checkbox"
          role="switch"
          checked={atStart}
          onChange={(event) => setAtStart(event.currentTarget.checked)}
        />
      </label>
      <button type="button" className="button" aria-disabled={checking} onClick={() => void checkNow()}>
        {t("settings.updates.check")}
      </button>
      <p className="dialog__status settings__status" role="status">
        {status}
      </p>
      {check === "failed" && (
        <div className="notice notice--error" role="alert">
          <Icon name="warning" />
          <p>{t("error.updateCheckFailed")}</p>
        </div>
      )}
      {offered && (
        <>
          <UpdateAction canInstall={offered.canInstall} />
          <PageFailure />
        </>
      )}
    </section>
  );
}

/** What a user who reports a problem can send. */
export function LogSection() {
  const { t } = useT();
  const id = useId();
  const [failed, setFailed] = useState(false);

  const open = async () => {
    setFailed(false);
    try {
      await openLogFolder();
    } catch {
      setFailed(true);
    }
  };

  return (
    <section className="settings__section" aria-labelledby={id}>
      <h3 id={id} className="settings__heading">
        {t("settings.log")}
      </h3>
      <p id={`${id}-text`} className="dialog__text">
        {t("settings.log.text")}
      </p>
      <button type="button" className="button" aria-describedby={`${id}-text`} onClick={() => void open()}>
        <Icon name="folderPlain" />
        {t("settings.log.open")}
      </button>
      {failed && (
        <div className="notice notice--error" role="alert">
          <Icon name="warning" />
          <p>{t("error.logUnavailable")}</p>
        </div>
      )}
    </section>
  );
}
