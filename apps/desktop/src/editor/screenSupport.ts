// What the library and the inspector say about the second screen on this
// PC (`Preset.screen`): unavailable (greyed out, with what to do), a
// mirror, or nothing to add.
import { ScreenUnavailable, type ScreenSupport } from "../generated/types";

export interface ScreenNote {
  /** The action cannot run on this PC: greyed out. */
  unavailable: boolean;
  /** i18n key and its parameters. */
  key: string;
  params: Record<string, string>;
}

const REASONS: Record<ScreenUnavailable, string> = {
  [ScreenUnavailable.MissingPackages]: "screen.missingPackages",
  [ScreenUnavailable.NoScreenSharing]: "screen.noScreenSharing",
  [ScreenUnavailable.MediaFeaturePack]: "screen.mediaFeaturePack",
};

export function screenNote(support: ScreenSupport | undefined): ScreenNote | null {
  if (!support) return null;
  if (support.unavailable) {
    return {
      unavailable: true,
      key: REASONS[support.unavailable],
      params: { packages: support.packages.join(", ") },
    };
  }
  if (support.mirror) return { unavailable: false, key: "screen.mirror", params: {} };
  return null;
}
