import { describe, expect, it } from "vitest";
import { dot, step, validClientId } from "./discord";
import type { DiscordStatus, DiscordView } from "./types/discord";

const view = (status: DiscordStatus): DiscordView => ({
  live: true,
  clientId: "1447000000000000000",
  hasSecret: true,
  authorized: false,
  status,
});

describe("discord card", () => {
  it("accepts application ids only", () => {
    expect(validClientId("1447000000000000000")).toBe(true);
    expect(validClientId(" 1447000000000000000 ")).toBe(true);
    expect(validClientId("abc")).toBe(false);
    expect(validClientId("12")).toBe(false);
  });

  it("follows the setup steps", () => {
    expect(step(view({ state: "notSetUp" }))).toBe("application");
    expect(step(view({ state: "needsAuthorization", problem: null }))).toBe("authorize");
    expect(step(view({ state: "authorizing" }))).toBe("authorize");
    expect(step(view({ state: "connected" }))).toBe("ready");
    expect(step(view({ state: "closed" }))).toBe("closed");
  });

  it("says a refusal in red", () => {
    expect(dot(view({ state: "needsAuthorization", problem: "secret" }))).toBe("bg-cat-red");
    expect(dot(view({ state: "needsAuthorization", problem: null }))).toBe("bg-cat-orange");
    expect(dot(view({ state: "connected" }))).toBe("bg-cat-teal");
  });
});
