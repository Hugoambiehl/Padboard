// The Discord card's logic (#92), tested without the window.
import type { DiscordView } from "./types/discord";

/** How often the card reads the status again while it is shown. */
export const DISCORD_POLL_MS = 3000;

/** The redirect address the guide asks to register in the application. */
export const DISCORD_REDIRECT = "http://localhost";

/** A Discord application id: digits only (a snowflake). */
export function validClientId(id: string): boolean {
  return /^\d{15,25}$/.test(id.trim());
}

/** The card's step: what the user has to do next. */
export type DiscordStep = "application" | "authorize" | "ready" | "closed";

export function step(view: DiscordView): DiscordStep {
  switch (view.status.state) {
    case "notSetUp":
      return "application";
    case "needsAuthorization":
    case "authorizing":
      return "authorize";
    case "connected":
      return "ready";
    case "closed":
      return "closed";
  }
}

/** The dot's color class, as the other connection cards. */
export function dot(view: DiscordView): string {
  switch (view.status.state) {
    case "connected":
      return "bg-cat-teal";
    case "needsAuthorization":
      return view.status.problem ? "bg-cat-red" : "bg-cat-orange";
    case "authorizing":
      return "bg-cat-orange";
    default:
      return "bg-[#3A3D47]";
  }
}
