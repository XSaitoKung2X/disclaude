import type { Activity } from "./types.ts";

const C = {
  body: "#1b2130",
  bar: "#262e40",
  foot: "#3b465c",
  line: "#5eead4",
  violet: "#a78bfa",
  amber: "#fbbf24",
  gray: "#7b8496",
  cheek: "#f472b6",
  ink: "#e6e8ee",
};

/**
 * A still frame of the CSS animation, for renderers without CSS such as resvg. Every period is
 * stretched so that it divides `loop`, which makes the frames loop without a jump.
 */
export interface Frame {
  t: number;
  loop: number;
}

function phase(frame: Frame, period: number, delay = 0): number {
  const p = frame.loop / Math.max(1, Math.round(frame.loop / period));
  return ((((frame.t - delay) % p) + p) % p) / p;
}

const wave = (p: number) => (1 - Math.cos(2 * Math.PI * p)) / 2;
const num = (x: number) => String(Math.round(x * 100) / 100);

function blink(frame: Frame | undefined, period: number, cls = "dc-blink"): string {
  if (!frame) return ` class="${cls}"`;
  return phase(frame, period) < 0.5 ? "" : ` opacity="0.15"`;
}

function float(frame: Frame | undefined): string {
  if (!frame) return ` class="dc-float"`;
  const s = wave(phase(frame, 2));
  return ` transform="translate(0 ${num(-4 * s)})" opacity="${num(1 - 0.25 * s)}"`;
}

function bobSlow(frame: Frame | undefined): string {
  if (!frame) return ` class="dc-bob-slow"`;
  return ` transform="translate(0 ${num(-3 * wave(phase(frame, 3)))})"`;
}

function spin(frame: Frame | undefined): string {
  if (!frame) return ` class="dc-spin" style="transform-origin:108px 20px"`;
  return ` transform="rotate(${num(360 * phase(frame, 3))} 108 20)"`;
}

function dash(frame: Frame | undefined): string {
  if (!frame) return ` class="dc-dash"`;
  const p = phase(frame, 0.6);
  return ` transform="translate(${num(4 - 8 * p)} 0)" opacity="${num(1 - 0.7 * p)}"`;
}

function typed(frame: Frame | undefined, index: number): string {
  if (!frame) return "";
  return phase(frame, 1.2, index * 0.3) < 0.33 ? ` opacity="0.2"` : "";
}

function bodyPeriod(activity: Activity): number {
  if (activity === "idle") return 5;
  return activity === "running" || activity === "coding" ? 0.9 : 2.4;
}

/** Frame length of the animated GIFs. GIF delays are whole centiseconds. */
export const GIF_FRAME_MS = 80;

export function mascotLoopSecs(activity: Activity): number {
  return activity === "idle" ? 4.8 : 2.4;
}

/** The frames of one loop as SVG strings. */
export function mascotFrames(activity: Activity, size: number): string[] {
  const loop = mascotLoopSecs(activity);
  const count = Math.round((loop * 1000) / GIF_FRAME_MS);
  return Array.from({ length: count }, (_, i) =>
    mascotSvg(activity, { size, frame: { t: (i * GIF_FRAME_MS) / 1000, loop } }),
  );
}

function antennaColor(activity: Activity): string {
  switch (activity) {
    case "waitingApproval":
      return C.amber;
    case "waitingReply":
      return C.violet;
    case "idle":
      return C.gray;
    default:
      return C.line;
  }
}

function eye(activity: Activity, frame?: Frame): string {
  if (activity === "idle") {
    return `<rect x="54" y="66" width="14" height="4" rx="2" fill="${C.gray}"/>`;
  }
  const dx = activity === "reading" ? 6 : 0;
  return `<g class="dc-eye"><rect x="${54 + dx}" y="54" width="12" height="18" rx="2" fill="${C.line}"${blink(frame, 1.1)}/></g>`;
}

function prompt(activity: Activity, frame?: Frame): string {
  const color = activity === "idle" ? C.gray : C.ink;
  const underscore =
    activity === "running"
      ? `<rect x="54" y="76" width="12" height="3" rx="1.5" fill="${C.line}"${blink(frame, 1.1)}/>`
      : "";
  return `<path d="M36 56 L46 63 L36 70" fill="none" stroke="${color}" stroke-width="4" stroke-linecap="round" stroke-linejoin="round"/>${underscore}`;
}

function accessory(activity: Activity, frame?: Frame): string {
  switch (activity) {
    case "thinking":
      return `<g${float(frame)}><circle cx="98" cy="22" r="3" fill="${C.ink}"/><circle cx="106" cy="14" r="4" fill="${C.ink}"/><circle cx="116" cy="6" r="5" fill="${C.ink}"/></g>`;
    case "reading":
      return `<g fill="${C.gray}"><rect x="74" y="56" width="20" height="3" rx="1.5"/><rect x="74" y="63" width="16" height="3" rx="1.5"/><rect x="74" y="70" width="18" height="3" rx="1.5"/></g>`;
    case "coding":
      return `<g${frame ? "" : ` class="dc-type"`}><rect x="36" y="80" width="16" height="4" rx="2" fill="${C.violet}"${typed(frame, 0)}/><rect x="56" y="80" width="10" height="4" rx="2" fill="${C.line}"${typed(frame, 1)}/><rect x="70" y="80" width="20" height="4" rx="2" fill="${C.amber}"${typed(frame, 2)}/></g>`;
    case "running":
      return `<g stroke="${C.line}" stroke-width="3" stroke-linecap="round"${dash(frame)}><path d="M6 50 H18"/><path d="M2 62 H16"/><path d="M6 74 H18"/></g>`;
    case "researching":
      return `<g${bobSlow(frame)}><circle cx="104" cy="92" r="10" fill="none" stroke="${C.amber}" stroke-width="4"/><path d="M111 99 L121 109" stroke="${C.amber}" stroke-width="5" stroke-linecap="round"/></g>`;
    case "delegating":
      return [8, 104]
        .map(
          (x) =>
            `<g${bobSlow(frame)}><rect x="${x}" y="70" width="18" height="16" rx="4" fill="${C.body}" stroke="${C.violet}" stroke-width="2.5"/><rect x="${x + 7}" y="75" width="4" height="6" fill="${C.violet}"/></g>`,
        )
        .join("");
    case "usingTools":
      return `<g${spin(frame)}><circle cx="108" cy="20" r="7" fill="none" stroke="${C.amber}" stroke-width="4"/><path d="M108 8 V12 M108 28 V32 M96 20 H100 M116 20 H120" stroke="${C.amber}" stroke-width="4" stroke-linecap="round"/></g>`;
    case "compacting":
      return `<g stroke="${C.line}" stroke-width="3" stroke-linecap="round" fill="none"><path d="M10 50 L18 58 L10 66"/><path d="M118 50 L110 58 L118 66"/></g>`;
    case "waitingApproval":
      return `<g${float(frame)}><circle cx="106" cy="16" r="11" fill="${C.amber}"/><rect x="104" y="8" width="4" height="10" rx="2" fill="${C.body}"/><circle cx="106" cy="23" r="2.2" fill="${C.body}"/></g>`;
    case "waitingReply":
      return `<g${float(frame)}><path d="M94 6 H120 A6 6 0 0 1 126 12 V24 A6 6 0 0 1 120 30 H104 L97 36 L98 30 H94 A6 6 0 0 1 88 24 V12 A6 6 0 0 1 94 6 Z" fill="${C.violet}"/><path d="M102 14 A5 5 0 1 1 108 19 V21" fill="none" stroke="${C.body}" stroke-width="3" stroke-linecap="round"/><circle cx="108" cy="25.5" r="1.8" fill="${C.body}"/></g>`;
    case "idle":
      return `<g fill="none" stroke="${C.gray}" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"${float(frame)}><path d="M96 18 H104 L96 26 H104"/><path d="M108 4 H118 L108 14 H118"/></g>`;
  }
}

export function mascotSvg(
  activity: Activity,
  options: { size?: number; title?: string; accessory?: boolean; frame?: Frame } = {},
): string {
  const size = options.size ?? 128;
  const frame = options.frame;
  const squash = activity === "compacting" ? "translate(0 12) scale(1 0.88)" : "";
  const bob = frame ? `translate(0 ${num(-3 * wave(phase(frame, bodyPeriod(activity))))})` : "";
  const bodyTransform = [bob, squash].filter(Boolean).join(" ");
  const waiting = activity === "waitingApproval" || activity === "waitingReply";
  const antenna = frame && waiting ? blink(frame, 1.4) : "";
  const title = options.title ? `<title>${escapeXml(options.title)}</title>` : "";
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128" width="${size}" height="${size}" role="img" class="dc-mascot dc-${activity}">${title}
<g class="dc-body"${bodyTransform ? ` transform="${bodyTransform}"` : ""}>
<path d="M64 30 V20" stroke="${C.gray}" stroke-width="3" stroke-linecap="round"/>
<circle cx="64" cy="16" r="5" fill="${antennaColor(activity)}" class="dc-antenna"${antenna}/>
<rect x="38" y="94" width="16" height="14" rx="6" fill="${C.foot}" class="dc-foot-l"/>
<rect x="74" y="94" width="16" height="14" rx="6" fill="${C.foot}" class="dc-foot-r"/>
<rect x="24" y="30" width="80" height="70" rx="14" fill="${C.body}" stroke="${C.line}" stroke-width="3"/>
<path d="M24 44 V42 A12 12 0 0 1 36 30 H92 A12 12 0 0 1 104 42 V44 Z" fill="${C.bar}"/>
<g fill="${C.gray}"><circle cx="35" cy="37" r="2.2"/><circle cx="42" cy="37" r="2.2"/><circle cx="49" cy="37" r="2.2"/></g>
${prompt(activity, frame)}
${eye(activity, frame)}
<ellipse cx="34" cy="88" rx="5" ry="3" fill="${C.cheek}" opacity="0.45"/>
<ellipse cx="94" cy="88" rx="5" ry="3" fill="${C.cheek}" opacity="0.45"/>
</g>
${options.accessory === false ? "" : accessory(activity, frame)}
</svg>`;
}

export function avatarSvg(size = 1024): string {
  const mascot = mascotSvg("thinking", { accessory: false });
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128" width="${size}" height="${size}">
<defs><radialGradient id="dc-avatar-bg" cx="50%" cy="45%" r="70%"><stop offset="0" stop-color="#1d3640"/><stop offset="1" stop-color="#0f1115"/></radialGradient></defs>
<rect width="128" height="128" fill="url(#dc-avatar-bg)"/>
<g transform="translate(64 66) scale(0.76) translate(-64 -60)">${mascot}</g>
</svg>`;
}

function escapeXml(text: string): string {
  return text.replace(/[<>&"']/g, (c) => `&#${c.charCodeAt(0)};`);
}

export const STATUS_ICONS = ["working", "approval", "reply", "idle"] as const;
export type StatusIcon = (typeof STATUS_ICONS)[number];

export function statusIconSvg(icon: StatusIcon, size = 64): string {
  const fill = { working: C.line, approval: C.amber, reply: C.violet, idle: C.gray }[icon];
  const glyph = {
    working: `<path d="M26 20 L46 32 L26 44 Z" fill="${C.body}"/>`,
    approval: `<rect x="29" y="15" width="6" height="22" rx="3" fill="${C.body}"/><circle cx="32" cy="46" r="3.5" fill="${C.body}"/>`,
    reply: `<path d="M24 25 A8 8 0 1 1 34 33 V37" fill="none" stroke="${C.body}" stroke-width="5" stroke-linecap="round"/><circle cx="34" cy="46" r="3.5" fill="${C.body}"/>`,
    idle: `<path d="M23 22 H41 L23 42 H41" fill="none" stroke="${C.body}" stroke-width="5" stroke-linecap="round" stroke-linejoin="round"/>`,
  }[icon];
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" width="${size}" height="${size}"><circle cx="32" cy="32" r="30" fill="${fill}" stroke="${C.body}" stroke-width="3"/>${glyph}</svg>`;
}
