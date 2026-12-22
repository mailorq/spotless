// SPDX-License-Identifier: GPL-3.0-or-later
import { type FocusEvent, useEffect, useRef, useState } from "react";
import { useT } from "../i18n";
import { actionError } from "../i18n/errors";
import { type Notice, useNoticeStore } from "../state/notices";
import { Icon } from "../ui/Icon";

const SHOWN_MS = 5000;
/** An error takes longer to read and to act on. */
const ERROR_SHOWN_MS = 12_000;
/**
 * The page behind a modal dialog is hidden from screen readers. A notice often comes as a dialog
 * closes, so its text reaches the live region only after that.
 */
const ANNOUNCE_AFTER_MS = 150;

/** The last notice above the player bar. It never takes the focus and stays while it is pointed at. */
export function Notices() {
  const { t } = useT();
  const notice = useNoticeStore((store) => store.notice);
  const latest = useNoticeStore((store) => store.announcement ?? store.notice);
  const [announced, setAnnounced] = useState<Notice | null>(null);
  const text = (shown: Notice | null) =>
    shown === null ? "" : "error" in shown ? t(actionError(shown.error)) : shown.text;

  useEffect(() => {
    const timer = setTimeout(() => setAnnounced(latest), latest === null ? 0 : ANNOUNCE_AFTER_MS);
    return () => clearTimeout(timer);
  }, [latest]);

  // Empty in between, so that the same words are read out again.
  const current = announced?.id === latest?.id ? announced : null;
  const failed = current !== null && "error" in current;
  return (
    <>
      <p className="visually-hidden" role="status">
        {failed ? "" : text(current)}
      </p>
      <p className="visually-hidden" role="alert">
        {failed ? text(current) : ""}
      </p>
      {notice && <Toast key={notice.id} text={text(notice)} failed={"error" in notice} />}
    </>
  );
}

function Toast({ text, failed }: { text: string; failed: boolean }) {
  const { t } = useT();
  const dismiss = useNoticeStore((store) => store.dismiss);
  const [held, setHeld] = useState(false);
  const toastRef = useRef<HTMLDivElement>(null);
  /** What had the focus before it came here. */
  const focusedBefore = useRef<HTMLElement | null>(null);

  useEffect(() => {
    if (held) return;
    const timer = setTimeout(dismiss, failed ? ERROR_SHOWN_MS : SHOWN_MS);
    return () => clearTimeout(timer);
  }, [held, failed, dismiss]);

  const onFocus = (event: FocusEvent) => {
    setHeld(true);
    if (event.relatedTarget instanceof HTMLElement) focusedBefore.current = event.relatedTarget;
  };
  const close = () => {
    const hadFocus = toastRef.current?.contains(document.activeElement);
    dismiss();
    if (!hadFocus) return;
    const target = focusedBefore.current?.isConnected ? focusedBefore.current : document.getElementById("main");
    target?.focus({ preventScroll: true });
  };

  return (
    <div
      ref={toastRef}
      className={failed ? "toast toast--error" : "toast"}
      onPointerEnter={() => setHeld(true)}
      onPointerLeave={() => setHeld(false)}
      onFocus={onFocus}
      onBlur={() => setHeld(false)}
    >
      {failed && <Icon name="warning" />}
      <p className="toast__text" title={text}>
        {text}
      </p>
      <button
        type="button"
        className="icon-button"
        aria-label={t("notice.dismiss")}
        title={t("notice.dismiss")}
        onClick={close}
      >
        <Icon name="close" />
      </button>
    </div>
  );
}
