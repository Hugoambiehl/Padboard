import { describe, expect, it } from "vitest";
import { icons } from "lucide";
import { iconToPaths, type IconNode } from "./paths";

// The built-in packs (#38, `packs/` at the repository's root) store each
// icon's name and its paths: they must still match Lucide after an upgrade.
const packs = import.meta.glob<Record<string, unknown>>("../../../../packs/*.json", {
  eager: true,
  import: "default",
});
const files = Object.keys(packs).map((path) => path.split("/").pop()!);
const byFile = Object.fromEntries(
  Object.entries(packs).map(([path, pack]) => [path.split("/").pop()!, pack]),
);

type Icon = { name: string; paths: string[] };
type Button = { label: string; icon?: Icon; activeLook?: { icon?: Icon } };
type Grid = { buttons: Button[] };

function grids(pack: Record<string, unknown>): Grid[] {
  if (pack.kind === "profile") {
    const profile = pack.profile as { pages: Grid[]; folders: Grid[] };
    return [...profile.pages, ...profile.folders];
  }
  return [pack.page as Grid, ...((pack.folders as Grid[] | undefined) ?? [])];
}

describe("built-in packs", () => {
  it("exist in English and French", () => {
    expect(files.length).toBeGreaterThan(0);
    for (const f of files.filter((f) => f.endsWith(".en.json"))) {
      expect(files).toContain(f.replace(".en.json", ".fr.json"));
    }
  });

  it.each(files)("%s draws Lucide's current icons", (file) => {
    for (const button of grids(byFile[file]!).flatMap((g) => g.buttons)) {
      for (const icon of [button.icon, button.activeLook?.icon]) {
        if (!icon) continue;
        const node = (icons as Record<string, IconNode | undefined>)[icon.name];
        expect(node, `${file}: ${button.label}: ${icon.name}`).toBeDefined();
        expect(icon.paths, `${file}: ${button.label}`).toEqual(iconToPaths(node!));
      }
    }
  });
});
