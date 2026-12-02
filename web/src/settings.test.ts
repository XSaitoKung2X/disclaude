import { describe, expect, it } from "vitest";
import { sessionNamesFor } from "./settings.ts";

describe("session names switch", () => {
  it("turns names on as title+project and off again", () => {
    expect(sessionNamesFor(true, "off")).toBe("title+project");
    expect(sessionNamesFor(false, "title+project")).toBe("off");
  });

  it("keeps a finer choice from config.json while switched on", () => {
    expect(sessionNamesFor(true, "all")).toBe("all");
    expect(sessionNamesFor(true, "title")).toBe("title");
    expect(sessionNamesFor(false, "all")).toBe("off");
  });
});
