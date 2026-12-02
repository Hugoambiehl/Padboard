import { describe, expect, it } from "vitest";
import fr from "./locales/fr.json";
import { rescueKey } from "./vdd";

describe("rescueKey", () => {
  it("never offers « Déconnecter cet écran » with one monitor (Windows hides it)", () => {
    expect(rescueKey(1)).toBe("extendedScreen.rescueOne");
    expect(rescueKey(0)).toBe("extendedScreen.rescueOne");
    expect(fr.extendedScreen.rescueOne).not.toContain("Déconnecter cet écran");
    expect(fr.extendedScreen.rescueOne).toContain("Écran du PC uniquement");
  });

  it("offers « Déconnecter cet écran » with several monitors", () => {
    expect(rescueKey(2)).toBe("extendedScreen.rescueSeveral");
    expect(fr.extendedScreen.rescueSeveral).toContain("Déconnecter cet écran");
  });

  it("gives both when the count is unknown", () => {
    expect(rescueKey(null)).toBe("extendedScreen.rescue");
    expect(rescueKey(undefined)).toBe("extendedScreen.rescue");
  });

  it("is the only rescue text: the install dialog has none of its own", () => {
    expect(fr.extendedScreen.dialog).not.toHaveProperty("rescue");
  });
});
