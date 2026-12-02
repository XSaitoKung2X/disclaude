import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { crc32, deflateSync } from "node:zlib";
import { Resvg } from "@resvg/resvg-js";
import {
  avatarSvg,
  GIF_FRAME_MS,
  mascotFrames,
  mascotSvg,
  STATUS_ICONS,
  statusIconSvg,
} from "../src/mascot.ts";
import { ACTIVITIES } from "../src/types.ts";
import { encodeGif } from "./gif.ts";

const root = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "assets", "mascot");
const size = 512;

mkdirSync(join(root, "svg"), { recursive: true });
mkdirSync(join(root, "png"), { recursive: true });
mkdirSync(join(root, "avatar"), { recursive: true });
mkdirSync(join(root, "gif"), { recursive: true });
const gifSize = 256;

function chunk(type: string, data: Buffer): Buffer {
  const head = Buffer.alloc(8);
  head.writeUInt32BE(data.length, 0);
  head.write(type, 4, "latin1");
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(Buffer.concat([head.subarray(4), data])), 0);
  return Buffer.concat([head, data, crc]);
}

// Discord avatars must not be transparent, so the avatar is written as RGB without an alpha channel.
function opaquePng(rgba: Uint8Array, width: number, height: number): Buffer {
  const stride = width * 3 + 1;
  const raw = Buffer.alloc(stride * height);
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const i = (y * width + x) * 4;
      if (rgba[i + 3] !== 255) throw new Error(`avatar pixel ${x},${y} is not opaque`);
      raw.set(rgba.subarray(i, i + 3), y * stride + 1 + x * 3);
    }
  }
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  header.set([8, 2, 0, 0, 0], 8);
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk("IHDR", header),
    chunk("IDAT", deflateSync(raw, { level: 9 })),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

for (const activity of ACTIVITIES) {
  const key = activity.toLowerCase();
  const svg = mascotSvg(activity, { size });
  writeFileSync(join(root, "svg", `${key}.svg`), `${svg}\n`);
  const png = new Resvg(svg, {
    fitTo: { mode: "width", value: size },
    background: "rgba(0,0,0,0)",
    font: { loadSystemFonts: false, defaultFontFamily: "monospace" },
  })
    .render()
    .asPng();
  writeFileSync(join(root, "png", `mascot-${key}.png`), png);
  console.log(`rendered mascot-${key}.png`);

  const frames = mascotFrames(activity, gifSize).map(
    (frame) =>
      new Resvg(frame, { background: "rgba(0,0,0,0)", font: { loadSystemFonts: false } }).render()
        .pixels,
  );
  writeFileSync(
    join(root, "gif", `mascot-${key}.gif`),
    encodeGif(frames, gifSize, gifSize, GIF_FRAME_MS),
  );
  console.log(`rendered mascot-${key}.gif`);
}

for (const icon of STATUS_ICONS) {
  const svg = statusIconSvg(icon, 256);
  writeFileSync(join(root, "svg", `status-${icon}.svg`), `${svg}\n`);
  const png = new Resvg(svg, { fitTo: { mode: "width", value: 256 }, background: "rgba(0,0,0,0)" })
    .render()
    .asPng();
  writeFileSync(join(root, "png", `status-${icon}.png`), png);
  console.log(`rendered status-${icon}.png`);
}

writeFileSync(join(root, "avatar", "avatar.svg"), `${avatarSvg()}\n`);
for (const size of [1024, 512]) {
  const image = new Resvg(avatarSvg(size), { fitTo: { mode: "width", value: size } }).render();
  writeFileSync(
    join(root, "avatar", `avatar-${size}.png`),
    opaquePng(image.pixels, image.width, image.height),
  );
  console.log(`rendered avatar-${size}.png`);
}
