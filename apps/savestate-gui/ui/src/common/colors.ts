// colors.ts — the arithmetic of colors the themes need: read a hex color,
// mix two, and how well one reads on another (WCAG contrast, from 1 to 21).

export interface Rgb {
  r: number;
  g: number;
  b: number;
}

/** `#rgb` or `#rrggbb`, nothing else. */
export const HEX = /^#(?:[0-9a-f]{3}|[0-9a-f]{6})$/i;
/** The same with how solid it is: `#rrggbbaa`. */
export const HEX_ALPHA = /^#[0-9a-f]{8}$/i;

const WHITE: Rgb = { r: 255, g: 255, b: 255 };
const BLACK: Rgb = { r: 0, g: 0, b: 0 };

/** `#rgb` as `#rrggbb`; the others as they are. */
export function fullHex(hex: string): string {
  return hex.length === 4 ? `#${[...hex.slice(1)].map((one) => one + one).join("")}` : hex;
}

export function rgbOf(hex: string): Rgb {
  const number = Number.parseInt(fullHex(hex).slice(1, 7), 16);
  return { r: number >> 16, g: (number >> 8) & 255, b: number & 255 };
}

export function hexOf({ r, g, b }: Rgb): string {
  return `#${[r, g, b].map((part) => Math.round(part).toString(16).padStart(2, "0")).join("")}`;
}

/** `percent` of the second color in the first: 0 = the first, 100 = the second. */
export function mix(first: string, second: string, percent: number): string {
  const [a, b, part] = [rgbOf(first), rgbOf(second), percent / 100];
  return hexOf({ r: a.r + (b.r - a.r) * part, g: a.g + (b.g - a.g) * part, b: a.b + (b.b - a.b) * part });
}

export function seeThrough(hex: string, solid: number): string {
  const { r, g, b } = rgbOf(hex);
  return `rgba(${r}, ${g}, ${b}, ${solid})`;
}

/** `#rrggbbaa` as it is seen over another color. */
export function over(top: string, below: string): string {
  return top.length === 9 ? mix(below, top, Number.parseInt(top.slice(7), 16) / 2.55) : top;
}

/** A color as people choose it: which one (0-360), how strong and how light
 *  (0-100). */
export interface Hsl {
  hue: number;
  strength: number;
  light: number;
}

export function hslOf(hex: string): Hsl {
  const { r, g, b } = rgbOf(hex);
  const [red, green, blue] = [r / 255, g / 255, b / 255];
  const [most, least] = [Math.max(red, green, blue), Math.min(red, green, blue)];
  const [sum, range] = [most + least, most - least];
  if (range === 0) return { hue: 0, strength: 0, light: sum * 50 };
  const turn = most === red ? (green - blue) / range : most === green ? (blue - red) / range + 2 : (red - green) / range + 4;
  return { hue: (turn * 60 + 360) % 360, strength: (range / (1 - Math.abs(sum - 1))) * 100, light: sum * 50 };
}

export function hexOfHsl({ hue, strength, light }: Hsl): string {
  const reach = (strength / 100) * Math.min(light / 100, 1 - light / 100);
  const part = (turn: number) => {
    const at = (turn + hue / 30) % 12;
    return (light / 100 - reach * Math.max(-1, Math.min(at - 3, 9 - at, 1))) * 255;
  };
  return hexOf({ r: part(0), g: part(8), b: part(4) });
}

/** How bright it looks, from 0 (black) to 1 (white). */
export function brightness(hex: string): number {
  const { r, g, b } = rgbOf(hex);
  const part = (value: number) => (value / 255 <= 0.04045 ? value / 255 / 12.92 : ((value / 255 + 0.055) / 1.055) ** 2.4);
  return 0.2126 * part(r) + 0.7152 * part(g) + 0.0722 * part(b);
}

export function contrast(first: string, second: string): number {
  const [a, b] = [brightness(first), brightness(second)];
  return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
}

/** White or black: the one that reads better on this color. */
export function textOn(background: string): string {
  return contrast(background, "#ffffff") >= contrast(background, "#000000") ? hexOf(WHITE) : hexOf(BLACK);
}

/** The nearest color that has this contrast with `other`: lighter on a dark
 *  one, darker on a light one. */
export function readable(color: string, other: string, least: number): string {
  const goal = textOn(other);
  for (let percent = 0; percent < 100; percent += 4) {
    const tried = mix(color, goal, percent);
    if (contrast(tried, other) >= least) return tried;
  }
  return goal;
}
