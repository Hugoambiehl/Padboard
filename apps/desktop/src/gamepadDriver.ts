import type { GamepadDriverError } from "./types/gamepadDriver";

type Translate = (key: string, params?: Record<string, unknown>) => string;

/** What went wrong installing or removing ViGEmBus, for the user. */
export function gamepadDriverErrorText(
  t: Translate,
  error: GamepadDriverError,
  version: string,
): string {
  switch (error.code) {
    case "unavailable":
      return t("gamepadDriver.error.unavailable", { version });
    case "network":
    case "install":
      return t(`gamepadDriver.error.${error.code}`, { detail: error.detail });
    case "checksum":
      return t("gamepadDriver.error.checksum", {
        received: error.received,
        expected: error.expected,
      });
    default:
      return t(`gamepadDriver.error.${error.code}`);
  }
}

/** A command's rejection as a `GamepadDriverError`. */
export function asGamepadDriverError(e: unknown): GamepadDriverError {
  return typeof e === "object" && e !== null && "code" in e
    ? (e as GamepadDriverError)
    : { code: "install", detail: String(e) };
}
