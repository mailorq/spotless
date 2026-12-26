// SPDX-License-Identifier: GPL-3.0-or-later
import { Component, type ReactNode, useEffect, useRef } from "react";
import { useT } from "../i18n";
import { reloadPage } from "../ipc/window";
import { Icon } from "../ui/Icon";
import { useLayout } from "./layout";
import { TitleBar } from "./TitleBar";

function Broken() {
  const { t } = useT();
  const layout = useLayout();
  const title = useRef<HTMLHeadingElement>(null);
  useEffect(() => title.current?.focus(), []);
  return (
    <div className="screen">
      <TitleBar />
      <div className="setup" data-layout={layout}>
        <main className="setup__card" aria-labelledby="broken-title">
          <div className="setup__art setup__art--warning" aria-hidden="true">
            <Icon name="warning" />
          </div>
          <h1 id="broken-title" className="setup__title" tabIndex={-1} ref={title}>
            {t("broken.title")}
          </h1>
          <p className="setup__lede">{t("broken.text")}</p>
          <div className="dialog__actions">
            <button type="button" className="button button--primary" onClick={reloadPage}>
              {t("broken.reload")}
            </button>
          </div>
        </main>
      </div>
    </div>
  );
}

/**
 * Stands in for a screen that fails while it renders. React would leave an empty page, and with it
 * a window without its buttons where the page draws them.
 */
export class Guard extends Component<{ children: ReactNode }, { failed: boolean }> {
  override state = { failed: false };

  static getDerivedStateFromError() {
    return { failed: true };
  }

  override render() {
    return this.state.failed ? <Broken /> : this.props.children;
  }
}
