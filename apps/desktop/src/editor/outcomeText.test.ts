import { describe, expect, it } from "vitest";
import { outcomeError } from "./outcomeText";

const t = (key: string, params?: Record<string, unknown>) =>
  params ? `${key} ${JSON.stringify(params)}` : key;

describe("outcomeError", () => {
  it("gives an HTTP request's status", () => {
    expect(
      outcomeError(t, {
        status: "error",
        code: "httpStatus",
        detail: "the server answered 404 Not Found",
        httpStatus: "404 Not Found",
      }),
    ).toBe('activity.errors.httpStatus {"status":"404 Not Found"}');
  });

  it("translates other codes", () => {
    expect(outcomeError(t, { status: "error", code: "notApproved", detail: "x" })).toBe(
      "activity.errors.notApproved",
    );
    expect(outcomeError(t, { status: "error", code: "httpStatus", detail: "x" })).toBe(
      "activity.errors.failed",
    );
  });

  it("says why the game controller cannot be used", () => {
    expect(outcomeError(t, { status: "error", code: "gamepadNoDriver", detail: "x" })).toBe(
      "activity.errors.gamepadNoDriver",
    );
    expect(outcomeError(t, { status: "error", code: "gamepadRestart", detail: "x" })).toBe(
      "activity.errors.gamepadRestart",
    );
  });
});
