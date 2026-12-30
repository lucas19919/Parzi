/** Text written straight on the wallpaper (the tabs, "Let's build in …") is white or near black,
 *  whichever reads better on the part of the picture behind it. */
export type Ink = "light" | "dark";
export type Rgb = [number, number, number];
export type Box = { x: number; y: number; w: number; h: number };
export type Pixels = { width: number; height: number; data: ArrayLike<number> };

export const LIGHT: Rgb = [255, 255, 255];
export const DARK: Rgb = [16, 20, 27];

const linear = (v: number) => ((v /= 255) <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
const luminance = ([r, g, b]: Rgb) => 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b);
const contrast = (a: number, b: number) => (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);

/** The better colour over `area` of a picture that covers `frame`, placed `down` of the way (0
 *  to 1) and washed with `wash` at `strength`. */
export function inkFor(pic: Pixels, frame: { w: number; h: number }, area: Box, down = 0.5, wash: Rgb = DARK, strength = 0): Ink {
  const scale = Math.max(frame.w / pic.width, frame.h / pic.height);
  const left = (frame.w - pic.width * scale) / 2;
  const top = (frame.h - pic.height * scale) * down;
  const clamp = (v: number, most: number) => Math.min(most, Math.max(0, Math.floor(v)));
  const x0 = clamp((area.x - left) / scale, pic.width - 1);
  const x1 = clamp((area.x + area.w - left) / scale, pic.width - 1);
  const y0 = clamp((area.y - top) / scale, pic.height - 1);
  const y1 = clamp((area.y + area.h - top) / scale, pic.height - 1);
  const lums: number[] = [];
  for (let y = y0; y <= y1; y++)
    for (let x = x0; x <= x1; x++) {
      const o = (y * pic.width + x) * 4;
      lums.push(luminance(wash.map((c, i) => pic.data[o + i] * (1 - strength) + c * strength) as Rgb));
    }
  const hard = (ink: Rgb) => {
    const all = lums.map((l) => contrast(l, luminance(ink))).sort((a, b) => a - b);
    return all[Math.floor(all.length * 0.2)];
  };
  // On middle tones the sums favour dark, but white with its shadow reads
  // better there: dark is for pictures bright enough to swallow white.
  return hard(LIGHT) * 2 >= hard(DARK) ? "light" : "dark";
}
