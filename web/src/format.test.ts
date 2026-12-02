import { describe, expect, it } from "vitest";
import { compactNumber, duration, escapeHtml, percent, sessionLabel } from "./format.ts";

describe("format", () => {
  it("compacts numbers", () => {
    expect(compactNumber(999)).toBe("999");
    expect(compactNumber(1_260)).toBe("1.3k");
    expect(compactNumber(2_000_000)).toBe("2M");
    expect(compactNumber(123_456_789)).toBe("123M");
  });

  it("formats durations", () => {
    expect(duration(5_000)).toBe("5s");
    expect(duration(65_000)).toBe("1m 05s");
    expect(duration(3_660_000)).toBe("1h 01m");
    expect(duration(-1)).toBe("0s");
  });

  it("formats percentages", () => {
    expect(percent(41.6)).toBe("42%");
    expect(percent(null)).toBe("–");
  });

  it("escapes html", () => {
    expect(escapeHtml(`<img src=x onerror="a">`)).not.toContain("<");
  });
});

describe("sessionLabel", () => {
  it("prefers the /rename title, then the generated title, then the folder", () => {
    expect(sessionLabel(undefined)).toBeNull();
    expect(sessionLabel({ project: "api" })).toBe("api");
    expect(sessionLabel({ aiTitle: "Fix login", project: "api" })).toBe("Fix login");
    expect(sessionLabel({ title: "Release", aiTitle: "x", branch: "main" })).toBe("Release (main)");
  });
});
