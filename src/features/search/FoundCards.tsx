// SPDX-License-Identifier: GPL-3.0-or-later
import {
  type FocusEvent,
  type KeyboardEvent,
  type Ref,
  useImperativeHandle,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import type { SearchResults } from "../../ipc/library";
import type { PlaylistCard } from "../../ipc/playlists";
import type { View } from "../../state/browse";
import { type CardKind, openFound, type Results } from "../../state/search";
import { hasCommand } from "../../ui/keys";
import { type PanelRow, rowKey } from "../library/panelRows";
import { PlaylistMenu } from "../playlists/PlaylistMenu";
import { type CardPlace, stepCard } from "./cardSteps";
import { FoundSection } from "./FoundSection";
import { useColumns } from "./useColumns";

interface Section {
  kind: CardKind;
  cards: PanelRow[];
  total: number;
}

function sectionsOf({ albums, artists, playlists }: SearchResults): Section[] {
  const sections: Section[] = [
    { kind: "albums", total: albums.total, cards: albums.items.map((album) => ({ kind: "album", album })) },
    { kind: "artists", total: artists.total, cards: artists.items.map((artist) => ({ kind: "artist", artist })) },
    {
      kind: "playlists",
      total: playlists.total,
      cards: playlists.items.map((playlist) => ({ kind: "playlist", playlist })),
    },
  ];
  return sections.filter(({ cards }) => cards.length > 0);
}

function viewOf(card: PanelRow): View | null {
  switch (card.kind) {
    case "album":
      return { kind: "album", album: card.album };
    case "artist":
      return { kind: "artist", artist: card.artist };
    case "playlist":
      return { kind: "playlist", playlist: card.playlist };
    default:
      return null;
  }
}

/** Each of these tells whether there was such a card to focus. */
export interface FoundCardsHandle {
  focusFirst: () => boolean;
  focusLast: () => boolean;
  focusOpened: () => boolean;
}

interface FoundCardsProps {
  found: SearchResults;
  expanded: Results["expanded"];
  /** The key of the card that was opened before the results came back. */
  opened: string | null;
  onLeaveTop: () => void;
  onLeaveBottom: () => void;
  ref: Ref<FoundCardsHandle>;
}

/** A card, or the button next to the heading of its kind. */
interface FocusedElement {
  element: Element;
  kind: CardKind | undefined;
  index: number;
}

interface MenuState {
  playlist: PlaylistCard;
  place: CardPlace;
  x: number;
  y: number;
}

/** The albums, artists and playlists found: one row of each kind, or all of them when asked for. */
export function FoundCards({ found, expanded, opened, onLeaveTop, onLeaveBottom, ref }: FoundCardsProps) {
  const { ref: measured, columns } = useColumns();
  const root = useRef<HTMLDivElement>(null);
  const focused = useRef<FocusedElement | null>(null);
  const [menu, setMenu] = useState<MenuState | null>(null);
  const sections = useMemo(
    () =>
      sectionsOf(found).map(({ kind, cards, total }) => {
        const all = expanded.has(kind);
        return { kind, total, all, cards: all ? cards : cards.slice(0, columns) };
      }),
    [found, expanded, columns],
  );

  const focusCard = ({ section, index }: CardPlace): boolean => {
    const list = root.current?.querySelectorAll('[role="listbox"]')[section];
    const card = list?.querySelector<HTMLElement>(`[data-index="${index}"]`) ?? null;
    card?.focus();
    return card !== null;
  };
  useImperativeHandle(ref, () => ({
    focusFirst: () => focusCard({ section: 0, index: 0 }),
    focusLast: () => {
      const last = sections.at(-1);
      return last !== undefined && focusCard({ section: sections.length - 1, index: last.cards.length - 1 });
    },
    focusOpened: () =>
      sections.some(({ cards }, section) => {
        const index = cards.findIndex((card) => rowKey(card) === opened);
        return index >= 0 && focusCard({ section, index });
      }),
  }));

  const onFocus = ({ target }: FocusEvent<HTMLElement>) => {
    const section = [...(root.current?.children ?? [])].findIndex((element) => element.contains(target));
    const card = target.closest<HTMLElement>("[data-index]");
    const index = card === null ? Infinity : Number(card.dataset.index);
    focused.current = { element: target, kind: sections[section]?.kind, index };
  };

  // Other results or another width of the window can take away what has the focus.
  useLayoutEffect(() => {
    const last = focused.current;
    if (last === null || last.element.isConnected || document.activeElement !== document.body) return;
    const section = sections.findIndex(({ kind }) => kind === last.kind);
    const cards = sections[section]?.cards ?? [];
    if (cards.length > 0) focusCard({ section, index: Math.min(last.index, cards.length - 1) });
  });

  const onKeyDown = (event: KeyboardEvent<HTMLElement>, section: number) => {
    const card = (event.target as HTMLElement).closest<HTMLElement>("[data-index]");
    if (card === null || hasCommand(event) || event.shiftKey || event.altKey) return;
    const counts = sections.map(({ cards }) => cards.length);
    const next = stepCard(counts, columns, { section, index: Number(card.dataset.index) }, event.key);
    if (next === null) return;
    event.preventDefault();
    if (next === "above") onLeaveTop();
    else if (next === "below") onLeaveBottom();
    else focusCard(next);
  };

  const activate = (card: PanelRow) => {
    const view = viewOf(card);
    if (view === null) return;
    openFound(view);
    // The card leaves the page together with the results.
    document.getElementById("main")?.focus();
  };

  if (sections.length === 0) return null;
  return (
    <div ref={root} className="found" onFocus={onFocus}>
      {sections.map(({ kind, cards, total, all }, section) => (
        <FoundSection
          key={kind}
          ref={section === 0 ? measured : undefined}
          kind={kind}
          cards={cards}
          total={total}
          expanded={all}
          columns={columns}
          opened={opened}
          onActivate={activate}
          onMenu={(playlist, index, x, y) => setMenu({ playlist, place: { section, index }, x, y })}
          onKeyDown={(event) => onKeyDown(event, section)}
        />
      ))}
      {menu && (
        <PlaylistMenu
          playlist={menu.playlist}
          from="results"
          x={menu.x}
          y={menu.y}
          onClose={(restoreFocus) => {
            setMenu(null);
            if (restoreFocus) focusCard(menu.place);
          }}
        />
      )}
    </div>
  );
}
