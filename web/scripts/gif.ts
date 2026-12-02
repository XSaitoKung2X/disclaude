import { createRequire } from "node:module";

// gifenc ships CommonJS for Node and ESM for bundlers with different default exports. Loading the
// CommonJS build in both the render script and vitest keeps one shape.
const { applyPalette, GIFEncoder, quantize } = createRequire(import.meta.url)(
  "gifenc",
) as typeof import("gifenc");

/**
 * Encodes RGBA frames as a looping GIF. GIF has only on/off transparency, so pixels at least half
 * opaque become opaque, blended over `matte` (a dark Discord background), and the rest transparent.
 * Each frame is cleared before the next one (disposal 2), so moving parts leave no trail.
 * The output depends only on the input.
 */
export function encodeGif(
  frames: Uint8Array[],
  width: number,
  height: number,
  delayMs: number,
  matte: [number, number, number] = [0x1e, 0x1f, 0x22],
): Uint8Array {
  const gif = GIFEncoder();
  for (const frame of frames) {
    const rgba = new Uint8Array(frame);
    const clear: boolean[] = [];
    for (let i = 0; i < rgba.length; i += 4) {
      const alpha = rgba[i + 3] ?? 0;
      clear.push(alpha < 128);
      for (let c = 0; c < 3; c++) {
        const value = rgba[i + c] ?? 0;
        rgba[i + c] = Math.round((value * alpha + (matte[c] ?? 0) * (255 - alpha)) / 255);
      }
      rgba[i + 3] = 255;
    }
    const palette = quantize(rgba, 255, { format: "rgb565" });
    const index = applyPalette(rgba, palette, "rgb565");
    const transparentIndex = palette.length;
    palette.push([0, 0, 0]);
    clear.forEach((isClear, i) => {
      if (isClear) index[i] = transparentIndex;
    });
    gif.writeFrame(index, width, height, {
      palette,
      delay: delayMs,
      repeat: 0,
      transparent: true,
      transparentIndex,
      dispose: 2,
    });
  }
  gif.finish();
  return gif.bytes();
}
