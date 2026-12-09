// Mirrors integrations/f1/mod.rs (`F1View`) by hand (#40).

export type F1Status =
  | { state: "off" }
  | { state: "portBusy" }
  | { state: "waiting" }
  | { state: "receiving"; format: number; supported: boolean };

export interface F1Settings {
  enabled: boolean;
  /** Where the game sends its telemetry. */
  port: number;
  /** Local ports every packet is relayed to. */
  forward: number[];
  /** Receives the game's broadcast too (listens on every address). */
  broadcast: boolean;
}

export interface F1View extends F1Settings {
  /** Listens for real (not in simulated test mode). */
  live: boolean;
  status: F1Status;
}

/** Why `set_f1` refused the settings. */
export type F1SettingsError = "port" | "tooManyForwards" | "forwardLoop";
