import { describe, expect, it } from "vitest";
import en from "./locales/en.json";
import fr from "./locales/fr.json";
import { asGamepadDriverError, gamepadDriverErrorText } from "./gamepadDriver";
import type { GamepadDriverError } from "./types/gamepadDriver";

const codes: GamepadDriverError[] = [
  { code: "unsupported" },
  { code: "unavailable", status: 404 },
  { code: "network", detail: "offline" },
  { code: "checksum", received: 1, expected: 2 },
  { code: "signature", detail: "signed by X" },
  { code: "refused" },
  { code: "notOurs" },
  { code: "restartPending" },
  { code: "install", detail: "boom" },
];

describe("gamepadDriverErrorText", () => {
  it("has a text for every error, in both languages", () => {
    for (const messages of [fr, en]) {
      const errors = messages.gamepadDriver.error as Record<string, string>;
      for (const error of codes) expect(errors[error.code], error.code).toBeTruthy();
    }
  });

  it("passes the details", () => {
    const t = (key: string, params?: Record<string, unknown>) =>
      `${key} ${JSON.stringify(params ?? {})}`;
    expect(gamepadDriverErrorText(t, { code: "network", detail: "offline" }, "1.22.0")).toContain(
      "offline",
    );
    expect(gamepadDriverErrorText(t, { code: "unavailable", status: 404 }, "1.22.0")).toContain(
      "1.22.0",
    );
  });

  it("reads any rejection", () => {
    expect(asGamepadDriverError({ code: "refused" })).toEqual({ code: "refused" });
    expect(asGamepadDriverError("oops")).toEqual({ code: "install", detail: "oops" });
  });
});
