// Profiles that follow the application in front (#39). Simulated test mode
// reads the application in front and the running programs from
// `foreground.json` in the test folder.
import { writeFile } from "node:fs/promises";
import { join } from "node:path";
import { afterAll, afterEach, beforeAll, describe, expect, it } from "vitest";
import { App, FakeTablet, t, withText } from "./harness";
import { Key } from "./webdriver";

let app: App;
let tablet: FakeTablet;
beforeAll(async () => {
  app = await App.start();
  tablet = await app.connectTablet("e2e-auto");
});
afterEach(async ({ task }) => {
  if (task.result?.state === "fail") await app?.shot(`FAILED ${task.name}`).catch(() => undefined);
});
afterAll(async () => {
  await app?.stop();
});

const profileMenu = () => app.session.find(`//button[@aria-haspopup='menu']`);

async function foreground(front: string | null, running: string[]) {
  await writeFile(
    join(app.dir, "foreground.json"),
    JSON.stringify({ front: front ? { program: front } : null, running }),
  );
}

describe("automatic profiles", () => {
  it("links a game to a profile", async () => {
    await app.session.click(await profileMenu());
    await app.clickText(t("profiles.create.action"), "button");
    await app.answerPrompt("ETS2", t("common.create"));
    await app.session.find(withText(`${t("profiles.label")} ETS2`, "button"));

    await app.session.click(await profileMenu());
    await app.session.click(await app.session.find("[data-profile-apps-open]"));
    await app.session.find("[data-profile-apps]");
    // A running program, found by searching…
    await app.session.click(await app.session.find("[data-add-running]"));
    await app.typeText(await app.session.find("[data-running-search]"), "truck");
    await app.session.waitUntil(
      async () => (await app.session.findAll("[data-running-program]")).length === 1,
      "only the searched program",
    );
    await app.session.click(
      await app.session.find(
        `//button[@data-running-program][normalize-space(.)='eurotrucks2.exe']`,
      ),
    );
    // …and a typed one.
    await app.typeText(await app.session.find("[data-typed-program]"), "ATS.exe");
    await app.session.click(await app.session.find("[data-add-typed]"));
    await app.session.waitUntil(
      async () => (await app.session.findAll("[data-profile-app]")).length === 2,
      "two linked applications",
    );
    await app.shot("auto-01-linked");
    await app.session.waitUntil(async () => {
      const config = JSON.parse(await app.readConfigFile("profiles.json"));
      return config.profiles[1]?.apps?.length === 2;
    }, "saved");
    const saved = JSON.parse(await app.readConfigFile("profiles.json"));
    expect(saved.profiles[1].apps).toEqual([
      { name: "eurotrucks2", program: "eurotrucks2.exe" },
      { name: "ats", program: "ats.exe" },
    ]);
    expect(saved.activeProfileId).toBe("demo");
    await app.session.chord(Key.Escape);
    await app.session.gone("[data-profile-apps]");
  });

  it("shows it while the game is in front, keeps it on alt-tab, goes back when it closes", async () => {
    let from = tablet.lines.length;
    await foreground("eurotrucks2.exe", ["eurotrucks2.exe", "obs64.exe"]);
    await tablet.waitFor(/^Layout "ETS2"/, from);
    await app.session.find("[data-auto-profile]");
    await app.shot("auto-02-shown");

    // Alt-tab to OBS: the tablet keeps ETS2.
    from = tablet.lines.length;
    await foreground("obs64.exe", ["eurotrucks2.exe", "obs64.exe"]);
    await new Promise((r) => setTimeout(r, 1500));
    expect(tablet.lines.slice(from).some((l) => l.startsWith('Layout "Démo"'))).toBe(false);

    // The game closes: back to the demo profile, never saved as active.
    await foreground("obs64.exe", ["obs64.exe"]);
    await tablet.waitFor(/^Layout "Démo"/, from);
    await app.session.gone("[data-auto-profile]");
    const config = JSON.parse(await app.readConfigFile("profiles.json"));
    expect(config.activeProfileId).toBe("demo");
  });

  it("lets a manual choice win until the application changes", async () => {
    let from = tablet.lines.length;
    await foreground("ats.exe", ["ats.exe"]);
    await tablet.waitFor(/^Layout "ETS2"/, from);
    // The editor is on ETS2 (just created): open the demo, show it.
    await app.session.click(await profileMenu());
    await app.clickText("Démo", "button");
    from = tablet.lines.length;
    await app.clickText(t("profiles.display"), "button");
    await tablet.waitFor(/^Layout "Démo"/, from);
    await app.session.gone("[data-auto-profile]");
    // Same game still in front: nothing changes.
    from = tablet.lines.length;
    await new Promise((r) => setTimeout(r, 1500));
    expect(tablet.lines.slice(from).some((l) => l.startsWith('Layout "ETS2"'))).toBe(false);
    // Away and back: ETS2 again.
    await foreground("obs64.exe", ["ats.exe", "obs64.exe"]);
    await new Promise((r) => setTimeout(r, 800));
    await foreground("ats.exe", ["ats.exe", "obs64.exe"]);
    await tablet.waitFor(/^Layout "ETS2"/, from);
  });
});
