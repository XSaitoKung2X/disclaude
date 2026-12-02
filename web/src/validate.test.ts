import { describe, expect, it } from "vitest";
import type { EditableConfig } from "./types.ts";
import { isValidImage, validate } from "./validate.ts";

function config(): EditableConfig {
  return {
    presence: {
      name: null,
      rotationSecs: 20,
      showSessions: true,
      showTokens: true,
      showModel: true,
      showRateLimits: false,
      sessionNames: "off",
      animated: false,
      labels: {},
      images: {},
    },
    states: {
      toolMap: { Edit: "coding" },
      interruptGraceSecs: 90,
      openToolLimitSecs: 600,
      idleAfterSecs: 600,
      removeAfterSecs: 1800,
    },
  };
}

describe("validate", () => {
  it("accepts the defaults", () => {
    expect(validate(config())).toEqual({});
  });

  it("reports each invalid field", () => {
    const c = config();
    c.presence.name = "x";
    c.presence.rotationSecs = 1;
    c.presence.labels.coding = "y";
    c.presence.images.idle = "http://insecure";
    c.states.removeAfterSecs = 600;
    expect(Object.keys(validate(c)).sort()).toEqual([
      "presence.images.idle",
      "presence.labels.coding",
      "presence.name",
      "presence.rotationSecs",
      "states.removeAfterSecs",
    ]);
  });

  it("accepts only the known session name modes", () => {
    const c = config();
    c.presence.sessionNames = "title+project";
    expect(validate(c)["presence.sessionNames"]).toBeUndefined();
    (c.presence as { sessionNames: string }).sessionNames = "everything";
    expect(validate(c)["presence.sessionNames"]).toContain("title+project");
  });

  it("rejects unknown activities in the tool map", () => {
    const c = config();
    (c.states.toolMap as Record<string, string>).Bash = "dancing";
    expect(validate(c)["states.toolMap"]).toContain("dancing");
  });
});

describe("isValidImage", () => {
  it("accepts asset keys and https URLs only", () => {
    expect(isValidImage("mascot-coding")).toBe(true);
    expect(isValidImage("https://example.com/a.gif")).toBe(true);
    expect(isValidImage("Mascot")).toBe(false);
    expect(isValidImage("https://")).toBe(false);
    expect(isValidImage("javascript:alert(1)")).toBe(false);
  });
});
