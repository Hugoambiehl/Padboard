// Mirrors integrations/trucks/setup.rs and games.rs by hand (#93).
import type { ApkError } from "./status";

export type TrucksGame = "ets2" | "ats";

export type ModuleState = { kind: "absent" } | { kind: "installed"; version: string | null };

export interface GameView {
  game: TrucksGame;
  folder: string;
  steam: boolean;
  module: ModuleState;
  /** The module is this Padboard's version. */
  current: boolean;
}

export interface TrucksView {
  games: GameView[];
  connected: { game: TrucksGame; folder: string; module: string } | null;
}

/** Why the module could not be installed or removed (`InstallError`). */
export type InstallError =
  | { code: "notAGame" }
  | { code: "inUse" }
  | { code: "permission"; detail: string }
  | { code: "io"; detail: string }
  | { code: "download"; reason: ApkError };
