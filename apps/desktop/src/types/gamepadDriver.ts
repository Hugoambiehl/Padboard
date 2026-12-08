// Hand-written mirror of apps/desktop/src-tauri/src/vigem/mod.rs
// (`GamepadDriverInfo`, `VigemError`). Keep both in sync.

/** ViGEmBus, the virtual game controller's driver on Windows (#41). */
export interface GamepadDriverInfo {
  /** Offered on this system (Windows x64). */
  offered: boolean;
  /** The bus is there and running (installed by Padboard or not). */
  installed: boolean;
  /** Installed by Padboard: « Retirer » is offered. */
  byPadboard: boolean;
  /** The ViGEmBus release Padboard downloads (pinned). */
  version: string;
  /** Removed; Windows deletes it at the next restart. */
  restartPending: boolean;
}

export type GamepadDriverError =
  | { code: "unsupported" }
  /** GitHub no longer serves the pinned release. */
  | { code: "unavailable"; status: number }
  | { code: "network"; detail: string }
  /** Not the pinned installer. */
  | { code: "checksum"; received: number; expected: number }
  | { code: "signature"; detail: string }
  /** The administrator prompt was refused. */
  | { code: "refused" }
  /** Installed by another program: never removed by Padboard. */
  | { code: "notOurs" }
  /** A removal waits for a restart. */
  | { code: "restartPending" }
  | { code: "install"; detail: string };
