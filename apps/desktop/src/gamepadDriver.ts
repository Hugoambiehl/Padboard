import type { GamepadDriverError, GamepadDriverInfo } from "./types/gamepadDriver";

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

/** How often the card reads the driver's state while it is shown: another
 * program (Sunshine…) may install or remove ViGEmBus meanwhile. */
export const DRIVER_POLL_MS = 3000;

/** Did what the card and the library show change? */
export function driverChanged(before: GamepadDriverInfo | null, after: GamepadDriverInfo): boolean {
  return (
    before === null ||
    before.installed !== after.installed ||
    before.byPadboard !== after.byPadboard ||
    before.restartPending !== after.restartPending
  );
}
