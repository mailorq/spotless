// SPDX-License-Identifier: GPL-3.0-or-later
// The contrast of the tokens, for the light of every cover there can be, and what may move.
import { globSync, readFileSync } from "node:fs";
import { MAX_CHROMA, TONES } from "./ui/light";

type Rgb = [number, number, number];
interface Colour {
  rgb: Rgb;
  alpha: number;
}

const css = readFileSync("src/styles.css", "utf8").replaceAll("\r\n", "\n");
const HUES = Array.from({ length: 72 }, (_, index) => index * 5);

function block(selector: string): Map<string, string> {
  const start = css.indexOf(`${selector} {`);
  expect(start, selector).toBeGreaterThan(-1);
  const text = css.slice(css.indexOf("{", start) + 1, css.indexOf("}", start)).replace(/\/\*[\s\S]*?\*\//g, "");
  const pairs = text.split(";").flatMap((line) => {
    const [name, value] = line.split(/:([\s\S]*)/);
    return name && value ? [[name.trim(), value.trim().replace(/\s+/g, " ")] as const] : [];
  });
  return new Map(pairs);
}

const base = block("\n:root");
const bySystem = block(':root:not([data-theme="light"])');
const byChoice = block('\n:root[data-theme="dark"]');
const themes = { light: base, dark: new Map([...base, ...byChoice]) };

/** Linear sRGB, with what lies outside of it cut off like a screen does. */
function oklch(lightness: number, chroma: number, hue: number): Rgb {
  const a = chroma * Math.cos((hue * Math.PI) / 180);
  const b = chroma * Math.sin((hue * Math.PI) / 180);
  const long = (lightness + 0.3963377774 * a + 0.2158037573 * b) ** 3;
  const medium = (lightness - 0.1055613458 * a - 0.0638541728 * b) ** 3;
  const short = (lightness - 0.0894841775 * a - 1.291485548 * b) ** 3;
  const cut = (value: number) => Math.min(1, Math.max(0, value));
  return [
    cut(4.0767416621 * long - 3.3077115913 * medium + 0.2309699292 * short),
    cut(-1.2684380046 * long + 2.6097574011 * medium - 0.3413193965 * short),
    cut(-0.0041960863 * long - 0.7034186147 * medium + 1.707614701 * short),
  ];
}

const encode = (value: number) => (value <= 0.0031308 ? value * 12.92 : 1.055 * value ** (1 / 2.4) - 0.055);
const decode = (value: number) => (value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4);

/** `part` of one colour over the other. */
function over(top: Rgb, part: number, under: Rgb): Rgb {
  return under.map((value, index) => decode(part * encode(top[index]!) + (1 - part) * encode(value))) as Rgb;
}

function contrast(first: Rgb, second: Rgb): number {
  const [dark, bright] = [first, second]
    .map(([red, green, blue]) => 0.2126 * red + 0.7152 * green + 0.0722 * blue)
    .sort((one, other) => one - other) as [number, number];
  return (bright + 0.05) / (dark + 0.05);
}

/** The lowest contrast of any of the first with any of the second. */
function least(first: readonly Rgb[], second: readonly Rgb[]): number {
  let lowest = Infinity;
  for (const one of first) for (const other of second) lowest = Math.min(lowest, contrast(one, other));
  return lowest;
}

it.each([
  ["--font-text", "manrope"],
  ["--font-display", "montserrat"],
])("%s begins with a bundled font that has Cyrillic letters", (token, name) => {
  const faces = readFileSync(`node_modules/@fontsource-variable/${name}/wght.css`, "utf8");
  const family = /^"([^"]+)"/.exec(base.get(token) ?? "")?.[1];
  expect(faces.match(/font-family: '([^']+)'/)?.[1]).toBe(family);
  expect(faces).toMatch(/unicode-range: [^;]*U\+400-45F/);
  expect(readFileSync("src/main.tsx", "utf8")).toContain(`import "@fontsource-variable/${name}/wght.css";`);
});

describe.each(["light", "dark"] as const)("the %s theme", (name) => {
  const tokens = themes[name];
  const number = (token: string) => {
    const value = Number.parseFloat(tokens.get(token) ?? "");
    expect(value, token).not.toBeNaN();
    return value;
  };
  const colour = (token: string): Colour => {
    const parts = /^oklch\(([\d.]+) ([\d.]+) ([\d.]+)(?: \/ ([\d.]+))?\)$/.exec(tokens.get(token) ?? "");
    expect(parts, token).not.toBeNull();
    const [lightness, chroma, hue] = parts!.slice(1, 4).map(Number) as [number, number, number];
    return { rgb: oklch(lightness, chroma, hue), alpha: Number(parts![4] ?? 1) };
  };
  const solid = (token: string): Rgb => {
    const { rgb, alpha } = colour(token);
    expect(alpha, token).toBe(1);
    return rgb;
  };
  /** Every light a cover can give, at its strongest and at half of that, and that of a grey one. */
  const lights = (kind: "view" | "now" | "ink") => {
    const most = Math.min(MAX_CHROMA, number(`--${kind}-limit`));
    return HUES.flatMap((hue) => [0, most / 2, most].map((chroma) => oklch(number(`--${kind}-lightness`), chroma, hue)));
  };
  /** The surfaces as they are, under the pointer, pressed and selected. */
  const touched = (surfaces: readonly Rgb[]) =>
    ["--state-hover", "--state-pressed", "--color-selected"]
      .map(colour)
      .flatMap(({ rgb, alpha }) => surfaces.map((under) => over(rgb, alpha, under)))
      .concat(surfaces);

  const surfaces = ["--color-bg", "--color-surface", "--color-overlay"].map(solid);
  const ground = lights("now").map((light) => over(light, number("--light-on-ground") / 100, solid("--color-bg")));
  const rowsOnLight = lights("view").map((light) =>
    over(light, number("--light-under-rows") / 100, solid("--color-surface")),
  );

  it("keeps every text readable on the surfaces, touched or not", () => {
    for (const text of ["--color-text", "--color-text-soft", "--color-text-muted"]) {
      expect(least([solid(text)], touched(surfaces)), text).toBeGreaterThanOrEqual(4.5);
      expect(least([solid(text)], [solid("--color-surface-raised")]), text).toBeGreaterThanOrEqual(4.5);
    }
  });

  it.each(["view", "now"] as const)("keeps a title, its caption and a button readable in every %s light", (kind) => {
    expect(least([solid("--color-text")], touched(lights(kind)))).toBeGreaterThanOrEqual(4.5);
    expect(least([solid("--color-text-soft")], lights(kind))).toBeGreaterThanOrEqual(4.5);
  });

  it("keeps the rows of the queue readable over the light, also under the pointer", () => {
    expect(least([solid("--color-text-soft")], touched(lights("now")))).toBeGreaterThanOrEqual(4.5);
  });

  it("keeps the rows readable where the light of the header ends in them", () => {
    expect(least([solid("--color-text-muted")], touched(rowsOnLight))).toBeGreaterThanOrEqual(4.5);
  });

  it("keeps the ground readable where the track that plays lights it", () => {
    expect(least([solid("--color-text-muted")], touched(ground))).toBeGreaterThanOrEqual(4.5);
  });

  it("keeps the ink of the track that plays readable, whatever the open view is lit by", () => {
    expect(least(lights("ink"), touched([...surfaces, ...rowsOnLight]))).toBeGreaterThanOrEqual(4.5);
  });

  it("keeps the controls and the focus ring in sight", () => {
    const under = [...surfaces, ...lights("view"), ...lights("now")];
    expect(least([solid("--color-accent-text")], [solid("--color-accent"), solid("--color-accent-hover")])).toBeGreaterThanOrEqual(4.5);
    expect(least([solid("--color-accent"), solid("--color-focus")], under)).toBeGreaterThanOrEqual(3);
    expect(least([solid("--color-border-strong")], surfaces)).toBeGreaterThanOrEqual(3);
  });

  it("keeps the play button in sight on every cover, by its ring where the button is lost", () => {
    const rule = block("\n.tile__play").get("box-shadow");
    expect(rule).toContain("0 0 0 2px var(--color-accent-text)");
    const greys = Array.from({ length: 101 }, (_, index) => Array<number>(3).fill(index / 100) as Rgb);
    const parts = [solid("--color-accent"), solid("--color-accent-text")];
    for (const cover of greys) expect(Math.max(...parts.map((part) => contrast(part, cover)))).toBeGreaterThanOrEqual(3);
  });

  it("shows how far a track has played: the ink on the ground, and on the rest of the bar", () => {
    const { rgb, alpha } = colour("--color-track");
    const rest = ground.map((under) => over(rgb, alpha, under));
    expect(least(lights("ink"), ground)).toBeGreaterThanOrEqual(3);
    expect(least([...lights("ink"), solid("--color-text")], rest)).toBeGreaterThanOrEqual(3);
  });

  it("keeps warnings and errors readable", () => {
    expect(least([solid("--color-danger")], [...surfaces, solid("--color-danger-surface")])).toBeGreaterThanOrEqual(4.5);
    expect(least([solid("--color-warning")], [solid("--color-warning-surface")])).toBeGreaterThanOrEqual(4.5);
  });

  it("keeps the buttons of the window readable, on the ground and on the red of the one that closes it", () => {
    expect(least([solid("--color-text-soft")], touched(ground))).toBeGreaterThanOrEqual(4.5);
    expect(least([oklch(1, 0, 0)], [solid("--color-window-close")])).toBeGreaterThanOrEqual(4.5);
  });

  it("sets the lights apart from the surface they fade into", () => {
    expect(least(lights("view"), [solid("--color-surface")])).toBeGreaterThanOrEqual(1.4);
  });
});

describe("what moves", () => {
  it("is never pulled past its end, and only that, or the wheel would not reach the list over a cover", () => {
    const blocks = [...css.matchAll(/([^{}]*)\{([^{}]*)\}/g)].map(([, selector, rules]) => ({
      selector: selector!.replace(/\/\*.*?\*\//gs, "").trim(),
      scrolls: rules!.includes("overflow: hidden auto;"),
      held: rules!.includes("overscroll-behavior: none;"),
    }));
    const held = blocks.filter((rule) => rule.held).map((rule) => rule.selector);
    const scrollers = blocks.filter((rule) => rule.scrolls).map((rule) => rule.selector);
    // What scrolls in a dialog hands the rest of the way to the dialog, which stops it.
    const inDialogs = [".files", ".picker", ".update__notes"];
    expect(scrollers).toEqual(expect.arrayContaining([".dialog", ...inDialogs]));
    expect(held).toEqual(["html", ...scrollers.filter((selector) => !inDialogs.includes(selector))]);
    expect(css.match(/overscroll-behavior/g)).toHaveLength(held.length);
  });

  it("is a list along its axis, never to the side", () => {
    const rules = [...css.matchAll(/^\s*overflow(?:-[xy]|-inline|-block)?: ([^;]+);/gm)].map(([rule]) => rule.trim());
    expect(rules).toContain("overflow: hidden auto;");
    expect(new Set(rules)).toEqual(new Set(["overflow: hidden;", "overflow: clip;", "overflow: hidden auto;"]));
    for (const file of globSync("src/**/*.tsx")) {
      expect(readFileSync(file, "utf8"), file).not.toMatch(/\boverflow[XY]?:/);
    }
  });

  it("is not the page, which has the size of the window and cannot be enlarged by a pinch", () => {
    expect(block("\nhtml,\nbody,\n#root").get("height")).toBe("100%");
    expect(block("\nhtml").get("overflow")).toBe("hidden");
    expect(block("\nhtml").get("touch-action")).toBe("pan-x pan-y");
    expect(block("\nbody").get("overflow")).toBe("clip");
    expect(css).not.toMatch(/height: 100d?vh/);
  });
});

it("takes clicks beside the open view while a cover flies, and covers nothing that lies over it", () => {
  expect(css).toMatch(/\n:root \{\n {2}view-transition-name: none;/);
  expect(block("\n::view-transition").get("pointer-events")).toBe("none");
  const named = [...css.matchAll(/([^{}]*)\{\s*view-transition-name: ([a-z]+);\s*\}/g)].map(([, selector, name]) => [selector!.split("*/").at(-1)!.trim(), name]);
  expect(named).toEqual([[":root", "none"], ["#main", "view"], [".queue--overlay", "queue"], [".toast", "toast"]]);
});

it("has one dark theme, chosen by the system or by the user", () => {
  expect([...bySystem]).toEqual([...byChoice]);
});

it("gives the placeholders the hues of their light", () => {
  TONES.forEach(({ hue }, tone) => expect(block(`\n.cover--tone-${tone}`).get("--tone-hue")).toBe(String(hue)));
});
