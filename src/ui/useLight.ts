// SPDX-License-Identifier: GPL-3.0-or-later
import { useEffect, useState } from "react";
import { coverAddress } from "../ipc/covers";
import { useLibraryVersion } from "./Cover";
import { type Light, lightOf } from "./light";

const SIDE = 32;

/** What was read before. A cover is named by its content, so its light never changes. */
const known = new Map<string, Light>();
const asked = new Map<string, Promise<Light | null>>();

/** The pixels of the small picture of a cover, brought down to a square of 32. */
async function pixelsOf(cover: string): Promise<Uint8ClampedArray> {
  const picture = new Image();
  picture.crossOrigin = "anonymous";
  // An address of its own: a copy that was loaded without that question cannot be read.
  picture.src = `${coverAddress(cover, "small")}?light`;
  await picture.decode();
  const canvas = document.createElement("canvas");
  canvas.width = SIDE;
  canvas.height = SIDE;
  const context = canvas.getContext("2d", { willReadFrequently: true });
  if (context === null) throw new Error("no canvas");
  context.drawImage(picture, 0, 0, SIDE, SIDE);
  return context.getImageData(0, 0, SIDE, SIDE).data;
}

/** The light of a cover, or null when its picture cannot be read. A failure is not kept, since an import can bring the file back. */
export function readLight(cover: string): Promise<Light | null> {
  const before = asked.get(cover);
  if (before) return before;
  const reading = pixelsOf(cover).then(
    (pixels) => {
      const light = lightOf(pixels);
      known.set(cover, light);
      return light;
    },
    () => {
      asked.delete(cover);
      return null;
    },
  );
  asked.set(cover, reading);
  return reading;
}

/**
 * The light of a cover, and `without` where there is none to read. While a new cover is read what
 * was there before it stays, so the window goes from one to the other and not by way of a third.
 */
export function useLight(cover: string | null | undefined, without: Light): Light {
  const version = useLibraryVersion();
  const [shown, setShown] = useState<{ cover: string; light: Light | null } | null>(null);

  useEffect(() => {
    if (!cover || known.has(cover)) return;
    let current = true;
    void readLight(cover).then((light) => {
      if (current) setShown({ cover, light });
    });
    return () => {
      current = false;
    };
  }, [cover, version]);

  const now = cover ? known.get(cover) : undefined;
  if (now !== undefined && shown?.light !== now) setShown({ cover: cover!, light: now });
  if (!cover) {
    if (shown !== null) setShown(null);
    return without;
  }
  if (now !== undefined) return now;
  if (shown === null || (shown.cover === cover && shown.light === null)) return without;
  return shown.light ?? without;
}
