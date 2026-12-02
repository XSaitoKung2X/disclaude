import { Resvg } from "@resvg/resvg-js";
import { describe, expect, it } from "vitest";
import { GIF_FRAME_MS, mascotFrames } from "../src/mascot.ts";
import { encodeGif } from "./gif.ts";

function render(svg: string): { pixels: Uint8Array; width: number; height: number } {
  const image = new Resvg(svg, {
    background: "rgba(0,0,0,0)",
    font: { loadSystemFonts: false },
  }).render();
  return { pixels: new Uint8Array(image.pixels), width: image.width, height: image.height };
}

describe("animated mascot", () => {
  it("encodes several frames of the right size, the same way every time", () => {
    const frames = mascotFrames("coding", 64).map(render);
    expect(frames.length).toBeGreaterThan(1);
    const { width, height } = frames[0] ?? { width: 0, height: 0 };
    const gif = encodeGif(
      frames.map((f) => f.pixels),
      width,
      height,
      GIF_FRAME_MS,
    );
    expect(new TextDecoder().decode(gif.subarray(0, 6))).toBe("GIF89a");
    const view = new DataView(gif.buffer, gif.byteOffset);
    expect(view.getUint16(6, true)).toBe(64);
    expect(view.getUint16(8, true)).toBe(64);
    const descriptors = gif.reduce(
      (n, byte, i) => n + (byte === 0x21 && gif[i + 1] === 0xf9 ? 1 : 0),
      0,
    );
    expect(descriptors).toBeGreaterThanOrEqual(frames.length);
    const again = encodeGif(
      frames.map((f) => f.pixels),
      width,
      height,
      GIF_FRAME_MS,
    );
    expect(Buffer.from(again).equals(Buffer.from(gif))).toBe(true);
  });

  it("moves between frames and loops back to the first one", () => {
    const frames = mascotFrames("waitingApproval", 64);
    expect(new Set(frames).size).toBeGreaterThan(1);
    expect(frames[0]).not.toContain("dc-float");
  });
});
