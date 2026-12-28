// SPDX-License-Identifier: GPL-3.0-or-later
import {
  type KeyboardEvent,
  type PointerEvent as ReactPointerEvent,
  type RefObject,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import { useT } from "../i18n";
import { LIMITS, type Panel, type PanelChoice, panelWidths, rememberPanels, resized, usePanels } from "../state/panels";
import { hasCommand } from "../ui/keys";
import { remToPx } from "../ui/useVirtualRows";

const STEP = 1;
const LARGE_STEP = 4;

const windowWidth = () => window.innerWidth / remToPx(1);

function onWindowResize(onChange: () => void) {
  window.addEventListener("resize", onChange);
  return () => window.removeEventListener("resize", onChange);
}

/**
 * Gives the shell the widths of its panels as properties, while they lie beside the view. Nothing
 * renders for it: a panel that is dragged is another layout of the same page.
 */
export function usePanelWidths(shell: RefObject<HTMLElement | null>, beside: boolean, queueOpen: boolean) {
  useLayoutEffect(() => {
    const element = shell.current;
    if (!element || !beside) return;
    const write = () => {
      const { library, queue } = panelWidths(usePanels.getState(), windowWidth(), queueOpen);
      element.style.setProperty("--panel-width", `${library}rem`);
      element.style.setProperty("--queue-width", `${queue}rem`);
    };
    write();
    const stops = [usePanels.subscribe(write), onWindowResize(write)];
    return () => {
      stops.forEach((stop) => stop());
      element.style.removeProperty("--panel-width");
      element.style.removeProperty("--queue-width");
    };
  }, [shell, beside, queueOpen]);
}

/** The gap between a panel and the view, by which the panel gets another width. */
export function Divider({ panel, queueOpen }: { panel: Panel; queueOpen: boolean }) {
  const { t } = useT();
  const choice = usePanels();
  const shown = panelWidths(choice, useSyncExternalStore(onWindowResize, windowWidth), queueOpen);
  const [moving, setMoving] = useState(false);
  const end = useRef<(() => void) | null>(null);
  useEffect(() => () => end.current?.(), []);
  /** The library grows to the right and the queue to the left. */
  const direction = panel === "library" ? 1 : -1;
  const covers = panel === "library" && choice.covers;

  const onPointerDown = (event: ReactPointerEvent<HTMLElement>) => {
    if (event.button !== 0 || end.current) return;
    const { currentTarget: divider, pointerId, clientX: from } = event;
    const before = usePanels.getState();
    const around = { windowWidth: windowWidth(), queueOpen };
    const width = panelWidths(before, around.windowWidth, queueOpen)[panel];
    const rem = remToPx(1);
    let x = from;
    let frame = 0;

    const follow = () => {
      frame = 0;
      usePanels.setState(resized(before, panel, width + (direction * (x - from)) / rem, around));
    };
    const onMove = (move: PointerEvent) => {
      if (move.pointerId !== pointerId) return;
      // It was let go where the page did not hear of it.
      if (move.buttons === 0) return stop();
      x = move.clientX;
      if (frame === 0) frame = requestAnimationFrame(follow);
    };
    const stop = () => {
      if (frame !== 0) {
        cancelAnimationFrame(frame);
        follow();
      }
      end.current = null;
      divider.removeEventListener("pointermove", onMove);
      divider.removeEventListener("lostpointercapture", stop);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("blur", stop);
      window.removeEventListener("keydown", onKey, true);
      if (divider.hasPointerCapture(pointerId)) divider.releasePointerCapture(pointerId);
      setMoving(false);
      rememberPanels();
    };
    const onUp = (up: PointerEvent) => {
      if (up.pointerId === pointerId) stop();
    };
    const onKey = (key: globalThis.KeyboardEvent) => {
      if (key.key !== "Escape") return;
      key.preventDefault();
      key.stopPropagation();
      cancelAnimationFrame(frame);
      frame = 0;
      usePanels.setState(before);
      stop();
    };

    // The pointer stays with the divider when it leaves the gap, and the window.
    divider.setPointerCapture(pointerId);
    divider.addEventListener("pointermove", onMove);
    divider.addEventListener("lostpointercapture", stop);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("blur", stop);
    window.addEventListener("keydown", onKey, true);
    end.current = stop;
    setMoving(true);
  };

  const change = (next: Partial<PanelChoice>) => {
    usePanels.setState(next);
    rememberPanels();
  };
  const restore = () => change(panel === "library" ? { library: null, covers: false } : { queue: null });
  // The keys stop at the least width, which is also the one the library opens with; Enter is for the covers.
  const resize = (to: number) =>
    change(resized(choice, panel, Math.max(LIMITS[panel].least, to), { windowWidth: windowWidth(), queueOpen }));
  const widen = (by: number) => {
    if (!covers) resize(shown[panel] + by);
    else if (by > 0) resize(LIMITS.library.least);
  };
  const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    if (end.current || hasCommand(event) || event.altKey) return;
    const step = event.shiftKey ? LARGE_STEP : STEP;
    switch (event.key) {
      case "ArrowRight":
        widen(direction * step);
        break;
      case "ArrowLeft":
        widen(-direction * step);
        break;
      case "Home":
        resize(LIMITS[panel].least);
        break;
      case "End":
        resize(LIMITS[panel].most);
        break;
      case "Enter":
        if (panel !== "library") return;
        change({ covers: !covers });
        break;
      case "Delete":
        restore();
        break;
      default:
        return;
    }
    event.preventDefault();
  };

  return (
    <>
      <div
        role="separator"
        className={`divider divider--${panel}${moving ? " divider--moving" : ""}`}
        tabIndex={0}
        aria-label={t(panel === "library" ? "divider.library" : "divider.queue")}
        aria-describedby={`${panel}-divider-hint`}
        aria-orientation="vertical"
        aria-controls={`${panel}-panel`}
        aria-valuemin={LIMITS[panel].least}
        aria-valuemax={Math.round(shown.most[panel])}
        aria-valuenow={covers ? LIMITS.library.least : Math.round(shown[panel])}
        aria-valuetext={covers ? t("divider.covers") : undefined}
        onPointerDown={onPointerDown}
        // The focus stays where it is, and with it the keys.
        onMouseDown={(event) => event.preventDefault()}
        onDoubleClick={restore}
        onKeyDown={onKeyDown}
      />
      <span id={`${panel}-divider-hint`} hidden>
        {t("divider.hint")} {panel === "library" && t("divider.libraryHint")}
      </span>
    </>
  );
}
