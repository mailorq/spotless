// SPDX-License-Identifier: GPL-3.0-or-later
import { type KeyboardEvent, type Ref, useState } from "react";
import { useT } from "../../i18n";
import type { MessageKey } from "../../i18n/messages";
import { MAX_PAGE } from "../../ipc/library";
import type { PlaylistCard } from "../../ipc/playlists";
import { type CardKind, expandCards } from "../../state/search";
import { LibraryCard } from "../library/LibraryCard";
import { type PanelRow, rowKey } from "../library/panelRows";

const HEADING: Record<CardKind, MessageKey> = {
  albums: "nav.albums",
  artists: "nav.artists",
  playlists: "nav.playlists",
};

interface FoundSectionProps {
  kind: CardKind;
  /** The cards on the screen, at least one. */
  cards: readonly PanelRow[];
  /** How many were found. */
  total: number;
  /** All cards are asked for rather than one row of them. */
  expanded: boolean;
  columns: number;
  /** The key of the card that starts with the tab stop, when it is one of these. */
  opened: string | null;
  onActivate: (card: PanelRow) => void;
  onMenu: (playlist: PlaylistCard, index: number, x: number, y: number) => void;
  onKeyDown: (event: KeyboardEvent<HTMLElement>) => void;
  ref?: Ref<HTMLDivElement>;
}

/** The cards of one kind with their heading, and the way to the ones that are not shown. */
export function FoundSection({
  kind,
  cards,
  total,
  expanded,
  columns,
  opened,
  onActivate,
  onMenu,
  onKeyDown,
  ref,
}: FoundSectionProps) {
  const { t, num } = useT();
  const [stop, setStop] = useState(opened);
  const tabStop = Math.max(
    0,
    cards.findIndex((card) => rowKey(card) === stop),
  );
  const headingId = `found-${kind}`;
  const moreId = `found-${kind}-more`;

  const more = () => {
    if (expanded) return t("search.showFewer");
    if (total > MAX_PAGE) return t("search.showSome", { shown: num(MAX_PAGE), total: num(total) });
    return t("search.showAll", { count: num(total) });
  };

  return (
    <section className="found__section" aria-labelledby={headingId}>
      <div className="found__label">
        <h3 id={headingId} className="found__title">
          {t(HEADING[kind])}
        </h3>
        {(expanded || total > cards.length) && (
          <button
            id={moreId}
            type="button"
            className="button button--quiet"
            aria-labelledby={`${moreId} ${headingId}`}
            aria-expanded={expanded}
            onClick={() => expandCards(kind, !expanded)}
          >
            {more()}
          </button>
        )}
      </div>
      <div
        ref={ref}
        className="found__cards"
        style={{ gridTemplateColumns: `repeat(${columns}, minmax(0, 1fr))` }}
        role="listbox"
        aria-labelledby={headingId}
        aria-orientation={expanded ? undefined : "horizontal"}
        onKeyDown={onKeyDown}
      >
        {cards.map((card, index) => (
          <LibraryCard
            key={rowKey(card)}
            from="results"
            row={card}
            index={index}
            selected={false}
            position={index + 1}
            setSize={total}
            tabStop={index === tabStop}
            onFocus={() => setStop(rowKey(card))}
            onActivate={onActivate}
            onMenu={onMenu}
          />
        ))}
      </div>
      {expanded && cards.length === MAX_PAGE && total > MAX_PAGE && (
        <p className="found__note">{t("search.limited", { shown: num(MAX_PAGE), total: num(total) })}</p>
      )}
    </section>
  );
}
