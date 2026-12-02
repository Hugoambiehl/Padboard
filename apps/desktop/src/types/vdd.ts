// Hand-written mirror of apps/desktop/src-tauri/src/vdd/mod.rs (`VddInfo`,
// `VddError`) and vdd/display.rs (`Side`). Keep both in sync.

/** Where the extended screen goes next to the PC's monitors. */
export type ScreenSide = "left" | "right";

export interface VddInfo {
  /** The extended screen can be offered (Windows x64). */
  offered: boolean;
  /** The virtual monitor exists (installed by Padboard or not). */
  installed: boolean;
  /** Installed by Padboard: the uninstaller offers to remove it. */
  byPadboard: boolean;
  /** The Virtual Display Driver release Padboard downloads (pinned). */
  version: string;
  side: ScreenSide;
  /** Physical monitors on the desktop now (the rescue text); null: unknown. */
  physicalMonitors: number | null;
}

export type VddError =
  | { code: "unsupported" }
  /** GitHub no longer serves the pinned release. */
  | { code: "unavailable"; status: number }
  | { code: "network"; detail: string }
  /** Not the pinned archive. */
  | { code: "checksum"; received: number; expected: number }
  | { code: "signature"; file: string; detail: string }
  /** The administrator prompt was refused. */
  | { code: "refused" }
  /** The driver was not accepted in « Sécurité de Windows »: nothing left. */
  | { code: "driverDeclined" }
  | { code: "install"; detail: string };
