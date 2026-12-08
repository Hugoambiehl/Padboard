import { describe, expect, it } from "vitest";
import { errorStillHolds } from "./trucks";
import type { TrucksView } from "./types/trucks";

const closed: TrucksView = { games: [], connected: null };
const running: TrucksView = {
  games: [],
  connected: { game: "ets2", folder: "C:/ETS2", module: "0.7.0" },
};

describe("errorStillHolds", () => {
  it("drops « the game is running » once the game is gone", () => {
    expect(errorStillHolds("inUse", running)).toBe(true);
    expect(errorStillHolds("inUse", closed)).toBe(false);
  });

  it("keeps the other errors and has nothing without one", () => {
    expect(errorStillHolds("permission", closed)).toBe(true);
    expect(errorStillHolds(null, running)).toBe(false);
  });
});
