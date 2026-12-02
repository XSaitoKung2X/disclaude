import { describe, expect, it } from "vitest";
import { avatarSvg, mascotSvg } from "./mascot.ts";
import { ACTIVITIES } from "./types.ts";

describe("mascot", () => {
  it("renders a distinct pose for every activity", () => {
    const poses = new Set(ACTIVITIES.map((a) => mascotSvg(a).replace(/dc-\w+ /g, "")));
    expect(poses.size).toBe(ACTIVITIES.length);
  });

  it("escapes the title", () => {
    expect(mascotSvg("idle", { title: "<b>" })).toContain("<title>&#60;b&#62;</title>");
  });

  it("renders the avatar on an opaque background without accessories", () => {
    const svg = avatarSvg(512);
    expect(svg).toMatch(/^<svg[^>]*width="512" height="512"/);
    expect(svg).toContain('<rect width="128" height="128" fill="url(#dc-avatar-bg)"/>');
    expect(svg).not.toContain("dc-float");
  });
});
