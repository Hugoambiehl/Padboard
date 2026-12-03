// A configuration written by a newer Padboard: its unknown actions only
// touch their own buttons (greyed out, refused when pressed, kept whole in
// the file), never the rest of the configuration.
import { afterAll, afterEach, beforeAll, describe, expect, it } from "vitest";
import { App, FakeTablet, literal, t } from "./harness";

const future = {
  type: "httpRequest",
  params: { url: "https://example.org", method: "POST" },
};
const futureObs = {
  type: "obs",
  params: { command: "source_visibility", target: "Caméra 1", scene: "Partie", mode: "show" },
};
const button = (id: string, col: number, label: string, action: unknown) => ({
  id,
  row: 0,
  col,
  label,
  color: "violet",
  action,
});
const profiles = {
  version: 2,
  activeProfileId: "future",
  profiles: [
    {
      id: "future",
      name: "Profil du futur",
      grid: { cols: 4, rows: 3 },
      pages: [
        {
          id: "page1",
          name: "Page 1",
          buttons: [
            button("http", 0, "Requête", future),
            button("camera", 1, "Caméra", futureObs),
            button("lock", 2, "Verrou", { type: "lock" }),
          ],
        },
      ],
      folders: [],
    },
  ],
};

let app: App;
let tablet: FakeTablet;
beforeAll(async () => {
  app = await App.start("fr", {}, { "profiles.json": profiles });
  tablet = await app.connectTablet("e2e-compat");
});
afterEach(async ({ task }) => {
  if (task.result?.state === "fail") await app?.shot(`FAILED ${task.name}`).catch(() => undefined);
});
afterAll(async () => {
  await app?.stop();
});

describe("actions from a newer version", () => {
  it("keep the configuration and show their buttons as unsupported", async () => {
    await app.expectCell(0, 0, "Requête");
    await app.expectCell(0, 1, "Caméra");
    await app.expectCell(0, 2, "Verrou");
    expect(await app.log()).toContain("action not supported by this version of Padboard");

    await app.select(0, 0);
    await app.session.find(
      `//*[@data-unsupported-hint][contains(., ${literal("« httpRequest »")})]`,
    );
    await app.shot("compat-01-inspector");

    await tablet.waitFor(/^State http: active=false unavailable=true$/);
    await tablet.waitFor(/^State camera: active=false unavailable=true$/);
  });

  it("are refused when pressed, other buttons still run", async () => {
    const from = tablet.lines.length;
    tablet.press("camera");
    await tablet.waitFor(/^Error from the PC: ActionFailed .*not supported by this version/, from);
    tablet.press("lock");
    await app.session.waitUntil(
      async () => (await app.actions()).some((a) => a.type === "lock"),
      "the lock button should still run",
    );
    expect((await app.actions()).map((a) => a.type)).toEqual(["lock"]);
  });

  it("are kept whole when the configuration is saved", async () => {
    await app.select(0, 2);
    const input = await app.session.find(
      `//label[span[normalize-space(.)=${literal(t("inspector.label"))}]]//input`,
    );
    await app.session.clear(input);
    await app.typeText(input, "Verrouiller");
    await app.expectCell(0, 2, "Verrouiller");
    await app.session.waitUntil(
      async () => JSON.stringify(await app.savedConfig()).includes("Verrouiller"),
      "the edit should be saved",
    );
    const saved = JSON.parse(JSON.stringify(await app.savedConfig()));
    const buttons = saved.profiles[0].pages[0].buttons;
    expect(buttons[0].action).toEqual({
      type: "unsupported",
      params: { kind: "httpRequest", raw: future },
    });
    expect(buttons[1].action).toEqual({
      type: "unsupported",
      params: { kind: "obs", raw: futureObs },
    });
  });
});
