// Mirrors integrations/discord/mod.rs (`DiscordView`) by hand (#92).

export type AuthProblem =
  "cancelled" | "timedOut" | "secret" | "clientId" | "network" | "expired" | "refused";

export type DiscordStatus =
  | { state: "notSetUp" }
  | { state: "closed" }
  | { state: "needsAuthorization"; problem: AuthProblem | null }
  | { state: "authorizing" }
  | { state: "connected" };

export interface DiscordView {
  /** The connection runs (not in simulated test mode). */
  live: boolean;
  clientId: string;
  hasSecret: boolean;
  /** An authorization is saved. */
  authorized: boolean;
  status: DiscordStatus;
}
