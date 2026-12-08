// The ETS2 / ATS card's logic (#93), tested without the window.
import type { InstallError, TrucksView } from "./types/trucks";

/** How often the card reads the games again while it is shown. */
export const TRUCKS_POLL_MS = 2000;

/** Does an install or removal error still describe the PC? « The game is
 * running » goes once no game is connected; the others stay until the
 * next action on the card. */
export function errorStillHolds(code: InstallError["code"] | null, view: TrucksView): boolean {
  if (code === null) return false;
  if (code === "inUse") return view.connected !== null;
  return true;
}
