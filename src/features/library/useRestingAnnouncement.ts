// SPDX-License-Identifier: GPL-3.0-or-later
import { useEffect } from "react";
import { lastNoticeId, useNoticeStore } from "../../state/notices";

const ANNOUNCE_AFTER_MS = 600;

/**
 * Reads a text out once it rests, for one that changes many times on its way, and takes it back
 * when it no longer holds. What was said in the meantime is the better news.
 */
export function useRestingAnnouncement(text: string) {
  useEffect(() => {
    if (text === "") return;
    const { announce, retract } = useNoticeStore.getState();
    const before = lastNoticeId();
    let said: number | null = null;
    const timer = setTimeout(() => {
      if (lastNoticeId() === before) said = announce(text);
    }, ANNOUNCE_AFTER_MS);
    return () => {
      clearTimeout(timer);
      if (said !== null) retract(said);
    };
  }, [text]);
}
