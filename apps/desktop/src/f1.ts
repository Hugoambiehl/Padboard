// The F1 telemetry card's logic (#40), tested without the window.
import type { F1Status } from "./types/f1";

/** How often the card reads the status again while it is shown. */
export const F1_POLL_MS = 3000;

/** The game's default telemetry port. */
export const F1_GAME_PORT = 20777;

/** A port typed by the user, or null. */
export function parsePort(text: string): number | null {
  const t = text.trim();
  if (!/^\d{1,5}$/.test(t)) return null;
  const n = Number(t);
  return n >= 1024 && n <= 65535 ? n : null;
}

/** « 20778, 20779 » → ports; null if one is not a port. Empty = none. */
export function parsePorts(text: string): number[] | null {
  const parts = text
    .split(/[\s,;]+/)
    .map((p) => p.trim())
    .filter((p) => p !== "");
  const ports = parts.map(parsePort);
  return ports.every((p) => p !== null) ? (ports as number[]) : null;
}

/** The status's i18n key under `f1.status`. */
export function statusKey(status: F1Status): string {
  if (status.state === "receiving") return status.supported ? "receiving" : "otherFormat";
  return status.state;
}

/** The dot's color class, as the other connection cards. */
export function dot(status: F1Status): string {
  switch (status.state) {
    case "receiving":
      return status.supported ? "bg-cat-teal" : "bg-cat-orange";
    case "portBusy":
      return "bg-cat-red";
    case "waiting":
      return "bg-cat-orange";
    case "off":
      return "bg-muted-2";
  }
}
