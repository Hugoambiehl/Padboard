// "Lancer une application" (#47): the installed applications listed by the
// PC (simulated test mode answers a fixed list), picked by name; the
// button is named after the application.
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { afterAll, afterEach, beforeAll, describe, expect, it } from "vitest";
import { App, literal, t, withText } from "./harness";
import { Key } from "./webdriver";

let app: App;
beforeAll(async () => {
  app = await App.start();
});
afterEach(async ({ task }) => {
  if (task.result?.state === "fail") await app?.shot(`FAILED ${task.name}`).catch(() => undefined);
});
afterAll(async () => {
  await app?.stop();
});

interface Saved {
  label: string;
  action: { type: string; params?: { target?: string; activate?: boolean } };
}
async function savedAt(row: number, col: number): Promise<Saved | undefined> {
  const config = JSON.parse(await readFile(join(app.dir, "config", "profiles.json"), "utf8"));
  const page = config.profiles[0].pages[0];
  return page.buttons.find((b: { row: number; col: number }) => b.row === row && b.col === col);
}

describe("application picker", () => {
  it("names the button after the application picked", async () => {
    const preset = await app.session.find(
      `//aside//button[.//span[normalize-space(.)=${literal(t("library.presets.launchApp.label"))}]]`,
    );
    await app.session.drag(preset, await app.cell(2, 3));
    await app.expectCell(2, 3, t("library.presets.launchApp.button"));
    await app.select(2, 3);

    await app.session.click(await app.session.find("[data-pick-app]"));
    await app.session.find("[data-app-picker]");
    await app.session.waitUntil(
      async () => (await app.session.findAll("[data-app]")).length === 3,
      "the three test applications",
    );
    await app.shot("apps-01-picker");
    await app.typeText(await app.session.find("[data-app-search]"), "obs");
    await app.session.waitUntil(
      async () => (await app.session.findAll("[data-app]")).length === 1,
      "one application left",
    );
    await app.session.click(await app.session.find("[data-app]"));
    await app.session.gone("[data-app-picker]");

    await app.expectCell(2, 3, "OBS Studio");
    await app.session.waitUntil(
      async () =>
        (await savedAt(2, 3))?.action.params?.target ===
        "/test/applications/com.obsproject.Studio.desktop",
      "the application saved as the target",
    );
    expect((await savedAt(2, 3))?.label).toBe("OBS Studio");
    // Windows only: Linux applications come forward themselves.
    expect(await app.session.findAll("[data-field=activate]")).toHaveLength(0);
    await app.shot("apps-02-picked");
  });

  it("still browses for a program, and closes with Escape", async () => {
    await app.session.click(await app.session.find("[data-pick-app]"));
    await app.session.find(withText(t("actions.form.apps.notListed")));
    await app.session.find("[data-app-browse]");
    await app.session.chord(Key.Escape);
    await app.session.gone("[data-app-picker]");
  });
});
