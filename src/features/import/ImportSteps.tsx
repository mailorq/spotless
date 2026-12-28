// SPDX-License-Identifier: GPL-3.0-or-later
import { useId } from "react";
import { useT } from "../../i18n";
import { ERROR_MESSAGE } from "../../i18n/errors";
import type { FolderChoice, ImportFinished, ImportProgress, ScanPreview } from "../../ipc/import";
import type { CommandError } from "../../ipc/invoke";
import { useImportStore } from "../../state/import";
import { chooseFolder } from "../../state/tools";
import { Icon } from "../../ui/Icon";
import { FileList } from "./FileList";
import { PlaylistChoice, PlaylistOutcome } from "./FolderPlaylist";
import { formatSize } from "./size";
import { StorageChoice } from "./StorageChoice";

export function ImportError({ error }: { error: CommandError }) {
  const { t } = useT();
  const stopOther = useImportStore((store) => store.stopOther);
  return (
    <div className="notice notice--error" role="alert">
      <Icon name="warning" />
      <p>{t(ERROR_MESSAGE[error])}</p>
      {error === "importRunning" && (
        <button type="button" className="button" onClick={stopOther}>
          {t("error.stopOther")}
        </button>
      )}
    </div>
  );
}

export function IntroStep({ choosing }: { choosing: boolean }) {
  const { t } = useT();
  const hide = useImportStore((store) => store.hide);
  return (
    <>
      <p className="dialog__text">{t("import.intro")}</p>
      <p className="dialog__note">{t("import.rights")}</p>
      {choosing && (
        <p className="dialog__status" role="status">
          {t("import.choosing")}
        </p>
      )}
      <div className="dialog__actions">
        <button type="button" className="button" onClick={hide}>
          {t("common.cancel")}
        </button>
        <button
          type="button"
          className="button button--primary"
          data-autofocus
          autoFocus
          aria-disabled={choosing}
          onClick={() => {
            if (!choosing) void chooseFolder();
          }}
        >
          <Icon name="folder" />
          {t("import.choose")}
        </button>
      </div>
    </>
  );
}

export function ScanStep({ folder }: { folder: FolderChoice }) {
  const { t } = useT();
  const stopScan = useImportStore((store) => store.stopScan);
  const text = t("import.scanning", { folder: folder.name });
  return (
    <>
      <p className="dialog__status" role="status">
        {text}
      </p>
      <div className="meter meter--busy" role="progressbar" aria-label={text}>
        <span className="meter__fill" />
      </div>
      <div className="dialog__actions">
        <button type="button" className="button button--primary" data-autofocus autoFocus onClick={stopScan}>
          {t("import.stopScan")}
        </button>
      </div>
    </>
  );
}

function Skipped({ preview }: { preview: ScanPreview }) {
  const { t, num } = useT();
  const id = useId();
  const counts = [
    ["import.skip.notAudio", preview.notAudio],
    ["import.skip.links", preview.links],
    ["import.skip.tooLarge", preview.tooLarge],
    ["import.skip.notFiles", preview.notFiles],
    ["import.skip.unreadable", preview.unreadable.length],
  ] as const;
  const shown = counts.filter(([, count]) => count > 0);
  if (shown.length === 0) return null;
  return (
    <section className="dialog__section" aria-labelledby={id}>
      <h3 id={id} className="dialog__subtitle">
        {t("import.skipped")}
      </h3>
      <dl className="facts">
        {shown.map(([key, count]) => (
          <div key={key} className="facts__row">
            <dt>{t(key)}</dt>
            <dd>{num(count)}</dd>
          </div>
        ))}
      </dl>
      {preview.unreadable.length > 0 && (
        <details className="disclosure">
          <summary>{t("import.unreadableList")}</summary>
          <FileList label={t("import.skip.unreadable")} files={preview.unreadable.map((path) => ({ path }))} />
        </details>
      )}
    </section>
  );
}

export function PreviewStep({ folder, preview, starting }: { folder: FolderChoice; preview: ScanPreview; starting: boolean }) {
  const { t, tn, num, locale } = useT();
  const storage = useImportStore((store) => store.storage);
  const setStorage = useImportStore((store) => store.setStorage);
  const start = useImportStore((store) => store.start);
  const hide = useImportStore((store) => store.hide);
  const formatsId = useId();
  const hasAudio = preview.audioFiles > 0;

  return (
    <>
      <p className="dialog__folder">
        <Icon name="folder" />
        <span>{folder.name}</span>
      </p>
      {hasAudio ? (
        <p className="dialog__summary">
          {t("import.found", {
            files: tn("import.audioFiles", preview.audioFiles),
            size: formatSize(preview.audioBytes, locale),
          })}
        </p>
      ) : (
        <p className="dialog__status" role="status">
          {t("import.noAudio")}
        </p>
      )}
      {preview.formats.length > 0 && (
        <section className="dialog__section" aria-labelledby={formatsId}>
          <h3 id={formatsId} className="dialog__subtitle">
            {t("import.formats")}
          </h3>
          <dl className="facts">
            {preview.formats.map((format) => (
              <div key={format.container} className="facts__row">
                <dt>{t(`container.${format.container}`)}</dt>
                <dd>{num(format.files)}</dd>
              </div>
            ))}
          </dl>
        </section>
      )}
      <Skipped preview={preview} />
      {preview.truncated && (
        <p className="notice notice--warning">
          <Icon name="warning" />
          <span>{t("import.truncated")}</span>
        </p>
      )}
      {hasAudio && <StorageChoice value={storage} onChange={setStorage} disabled={starting} />}
      {hasAudio && <PlaylistChoice folder={folder.name} disabled={starting} />}
      <div className="dialog__actions">
        <button type="button" className="button" onClick={hide}>
          {t("common.cancel")}
        </button>
        <button
          type="button"
          className={hasAudio ? "button" : "button button--primary"}
          data-autofocus={hasAudio ? undefined : true}
          onClick={() => void chooseFolder()}
        >
          {t("import.chooseAnother")}
        </button>
        {hasAudio && (
          <button
            type="button"
            className="button button--primary"
            data-autofocus
            autoFocus
            aria-disabled={starting}
            onClick={() => {
              if (!starting) void start();
            }}
          >
            {t("import.start")}
          </button>
        )}
      </div>
    </>
  );
}

/** `finished` adds the tracks that got other tags, which are counted after the last file. */
function Counts({ progress, finished = false }: { progress: ImportProgress; finished?: boolean }) {
  const { t, num } = useT();
  const counts = [
    ["import.count.imported", progress.imported],
    ["import.count.duplicates", progress.duplicates],
    ...(finished ? ([["import.count.updated", progress.updated]] as const) : []),
    ["import.count.refused", progress.refused],
    ["import.count.failed", progress.failed],
  ] as const;
  return (
    <dl className="counts">
      {counts.map(([key, count]) => (
        <div key={key} className="counts__item">
          <dt>{t(key)}</dt>
          <dd>{num(count)}</dd>
        </div>
      ))}
    </dl>
  );
}

export function ProgressStep({ progress, stopping }: { progress: ImportProgress; stopping: boolean }) {
  const { t, num } = useT();
  const stop = useImportStore((store) => store.stop);
  const hide = useImportStore((store) => store.hide);
  const ratio = progress.total > 0 ? Math.min(1, progress.done / progress.total) : 0;
  const text = t("import.progress", { done: num(progress.done), total: num(progress.total) });
  return (
    <>
      <div
        className="meter"
        role="progressbar"
        aria-label={t("import.importingUnknown")}
        aria-valuemin={0}
        aria-valuemax={progress.total}
        aria-valuenow={progress.done}
        aria-valuetext={text}
      >
        <span className="meter__fill" style={{ transform: `scaleX(${ratio})` }} />
      </div>
      <p className="dialog__summary">{text}</p>
      <Counts progress={progress} />
      {stopping && (
        <p className="dialog__status" role="status">
          {t("import.stopping")}
        </p>
      )}
      <p className="dialog__note">{t("import.background")}</p>
      <div className="dialog__actions">
        <button type="button" className="button button--danger" aria-disabled={stopping} onClick={stop}>
          {t("import.stop")}
        </button>
        <button type="button" className="button button--primary" data-autofocus autoFocus onClick={hide}>
          {t("import.hide")}
        </button>
      </div>
    </>
  );
}

export function ReportStep({ report, preview }: { report: ImportFinished; preview: ScanPreview | null }) {
  const { t, tn } = useT();
  const hide = useImportStore((store) => store.hide);
  const { progress, stopped } = report;
  const notTried = progress.total - progress.done;
  return (
    <>
      <Counts progress={progress} finished />
      {stopped !== null && notTried > 0 && <p className="dialog__summary">{tn("import.notTried", notTried)}</p>}
      {report.playlist !== null && <PlaylistOutcome made={report.playlist} stopped={stopped} />}
      {preview !== null && <Skipped preview={preview} />}
      {stopped === "noSpace" && (
        <p className="notice notice--warning">
          <Icon name="warning" />
          <span>{t("import.noSpaceHint")}</span>
        </p>
      )}
      {report.converted.length > 0 && (
        <section className="dialog__section">
          <h3 className="dialog__subtitle">
            {t("import.convertedList")}
          </h3>
          <p className="dialog__note">{t("import.convertedHint")}</p>
          <FileList label={t("import.convertedList")} files={report.converted.map((path) => ({ path }))} />
        </section>
      )}
      {report.refused.length > 0 && (
        <section className="dialog__section">
          <h3 className="dialog__subtitle">
            {t("import.refusedList")}
          </h3>
          <FileList
            label={t("import.refusedList")}
            files={report.refused.map((file) => ({ path: file.path, reason: t(`refusal.${file.reason}`) }))}
          />
        </section>
      )}
      {report.failed.length > 0 && (
        <section className="dialog__section">
          <h3 className="dialog__subtitle">
            {t("import.failedList")}
          </h3>
          <FileList
            label={t("import.failedList")}
            files={report.failed.map((file) => ({ path: file.path, reason: t(`failure.${file.reason}`) }))}
          />
        </section>
      )}
      <div className="dialog__actions">
        <button type="button" className="button" onClick={() => void chooseFolder()}>
          {t("import.again")}
        </button>
        <button type="button" className="button button--primary" data-autofocus autoFocus onClick={hide}>
          {t("import.done")}
        </button>
      </div>
    </>
  );
}
