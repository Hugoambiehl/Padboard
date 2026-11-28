import { describe, expect, it } from "vitest";
import { ScreenUnavailable } from "../generated/types";
import { screenNote } from "./screenSupport";

describe("screenNote", () => {
  it("says nothing for a ready extra screen or no source", () => {
    expect(screenNote(undefined)).toBeNull();
    expect(screenNote({ mirror: false, packages: [] })).toBeNull();
  });

  it("greys out an unavailable screen with the packages to install", () => {
    expect(
      screenNote({
        unavailable: ScreenUnavailable.MissingPackages,
        mirror: false,
        packages: ["gstreamer1.0-pipewire", "gstreamer1.0-plugins-good"],
      }),
    ).toEqual({
      unavailable: true,
      key: "screen.missingPackages",
      params: { packages: "gstreamer1.0-pipewire, gstreamer1.0-plugins-good" },
    });
    expect(
      screenNote({ unavailable: ScreenUnavailable.MediaFeaturePack, mirror: false, packages: [] })
        ?.key,
    ).toBe("screen.mediaFeaturePack");
  });

  it("tells a mirror apart", () => {
    expect(screenNote({ mirror: true, packages: [] })).toEqual({
      unavailable: false,
      key: "screen.mirror",
      params: {},
    });
  });
});
