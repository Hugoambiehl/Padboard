import type { VddError } from "./types/vdd";

type Translate = (key: string, params?: Record<string, unknown>) => string;

/** What went wrong installing or removing the virtual screen, for the user. */
export function vddErrorText(t: Translate, error: VddError, version: string): string {
  switch (error.code) {
    case "unavailable":
      return t("extendedScreen.error.unavailable", { version });
    case "network":
    case "install":
      return t(`extendedScreen.error.${error.code}`, { detail: error.detail });
    case "checksum":
      return t("extendedScreen.error.checksum", {
        received: error.received,
        expected: error.expected,
      });
    case "signature":
      return t("extendedScreen.error.signature", { file: error.file });
    default:
      return t(`extendedScreen.error.${error.code}`);
  }
}

/** A command's rejection as a `VddError`. */
export function asVddError(e: unknown): VddError {
  return typeof e === "object" && e !== null && "code" in e
    ? (e as VddError)
    : { code: "install", detail: String(e) };
}

/**
 * The rescue text's key, in the card and the install dialog: Windows
 * offers « Déconnecter cet écran » only with two physical monitors or more
 * (Windows test plan 28.4, 29.1); unknown: the text that gives both.
 */
export function rescueKey(physicalMonitors: number | null | undefined): string {
  if (physicalMonitors == null) return "extendedScreen.rescue";
  return physicalMonitors <= 1 ? "extendedScreen.rescueOne" : "extendedScreen.rescueSeveral";
}
