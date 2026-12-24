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

export function rgbOf(hex: string): Rgb {
  const digits = hex.length === 4 ? [...hex.slice(1)].map((one) => one + one).join("") : hex.slice(1, 7);
  const number = Number.parseInt(digits, 16);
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
