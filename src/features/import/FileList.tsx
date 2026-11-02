// SPDX-License-Identifier: GPL-3.0-or-later
import { useState } from "react";
import { remToPx, useVirtualRows } from "../../ui/useVirtualRows";

export interface FileEntry {
  path: string;
  reason?: string;
}

const ROW_REM = 3;
const PATH_ROW_REM = 2;

const never = () => false;

/** A report can name thousands of files, so only the visible ones are rendered. */
export function FileList({ label, files }: { label: string; files: readonly FileEntry[] }) {
  const [rem] = useState(() => remToPx(1));
  const withReasons = files.some((file) => file.reason !== undefined);
  // The rows hold no controls; the list itself takes the focus and scrolls with the keyboard.
  const { scrollRef, virtualizer } = useVirtualRows({
    count: files.length,
    estimateSize: () => (withReasons ? ROW_REM : PATH_ROW_REM) * rem,
    getItemKey: (index) => index,
    focusable: never,
  });

  return (
    <div ref={scrollRef} className="files" role="region" aria-label={label} tabIndex={0}>
      <ul className="virtual" style={{ height: virtualizer.getTotalSize() }}>
        {virtualizer.getVirtualItems().map((item) => {
          const file = files[item.index];
          if (!file) return null;
          return (
            <li
              key={item.key}
              className="files__row"
              aria-setsize={files.length}
              aria-posinset={item.index + 1}
              style={{ transform: `translateY(${item.start}px)`, height: item.size }}
            >
              <span className="files__path" title={file.path}>
                {file.path}
              </span>
              {file.reason !== undefined && <span className="files__reason">{file.reason}</span>}
            </li>
          );
        })}
      </ul>
    </div>
  );
}
