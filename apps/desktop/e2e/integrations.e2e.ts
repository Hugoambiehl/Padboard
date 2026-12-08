// Integration actions (#40), here the ETS2 / ATS ones: picked from the
// library, their states simulated in test mode (state.json), presses and
// holds recorded, never sent to a game.
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { afterAll, afterEach, beforeAll, describe, expect, it } from "vitest";
import { App, FakeTablet, literal, t } from "./harness";

let app: App;
let tablet: FakeTablet;
let id = "";
beforeAll(async () => {
  app = await App.start();
  tablet = await app.connectTablet("e2e-integrations");
});
afterEach(async ({ task }) => {
  if (task.result?.state === "fail") await app?.shot(`FAILED ${task.name}`).catch(() => undefined);
});
afterAll(async () => {
  await app?.stop();
});

interface Saved {
  id: string;
  subtitle?: string;
  action: { type: string; params?: Record<string, unknown> };
}

async function saved(): Promise<Saved | undefined> {
  const text = await readFile(join(app.dir, "config", "profiles.json"), "utf8");
  const buttons: Saved[] = JSON.parse(text).profiles[0].pages[0].buttons;
  return buttons.find((b) => b.action.type === "integration");
}

async function until(check: (b: Saved) => boolean, what: string) {
  await app.session.waitUntil(async () => {
    const b = await saved();
    return !!b && check(b);
  }, what);
}

/** Picks an option of a native select (WebKitWebDriver fires no `change`). */
async function choose(selector: string, value: string) {
  const select = await app.session.find(selector);
  await app.session.execute(
    `const [el, v] = arguments;
     el.value = v;
     el.dispatchEvent(new Event("change", { bubbles: true }));`,
    select,
    value,
  );
}

async function recorded(from: number, types: string[], what: string) {
  await app.session.waitUntil(
    async () => (await app.actions()).slice(from).length >= types.length,
    what,
  );
  expect((await app.actions()).slice(from).map((a) => a.type)).toEqual(types);
}

/** Writes the simulated state (the harness types only the core ones). */
async function trucks(states: Record<string, boolean | string> | "unavailable") {
  await app.setState({ integrations: { trucks: states } } as never);
}

describe("integration actions", () => {
  it("adds a truck action from its own library group", async () => {
    await app.session.find("[data-group=integration-trucks]");
    await app.select(2, 3);
    const lights = await app.session.find(
      `//aside//button[.//span[normalize-space(.)=${literal(t("library.presets.trucks.light.label"))}]]`,
    );
    await app.session.click(lights);
    await app.expectCell(2, 3, t("library.presets.trucks.light.label"));
    await until((b) => b.action.params?.action === "light", "the headlights button saved");
    id = (await saved())!.id;
    await app.shot("integrations-01-library");
  });

  it("shows the truck's state on the tablet", async () => {
    await trucks({ low_beam: true });
    await tablet.waitFor(new RegExp(`^Update ${id}: .* active`));
    const from = tablet.lines.length;
    await trucks("unavailable");
    await tablet.waitFor(new RegExp(`^Update ${id}: .*unavailable`), from);
  });

  it("records a tap", async () => {
    const from = (await app.actions()).length;
    tablet.press(id);
    await recorded(from, ["integration"], "the tap");
    const params = (await app.actions()).slice(from)[0]!.params as Record<string, unknown>;
    expect(params).toEqual({ integration: "trucks", action: "light" });
  });

  it("holds the horn while the finger is down", async () => {
    await choose("[data-field=integrationAction]", "horn");
    await until((b) => b.action.params?.action === "horn", "the horn");
    await app.session.click(await app.session.find("[data-field=hold]"));
    await until((b) => b.action.params?.hold === true, "hold mode saved");
    const from = (await app.actions()).length;
    tablet.hold(id, 400);
    await tablet.waitFor(/^Released /);
    await recorded(from, ["integrationDown", "integrationUp"], "the horn down then up");
  });

  it("shows a value as the subtitle", async () => {
    await choose("[data-field=integrationAction]", "speed");
    await until((b) => b.action.params?.action === "speed", "the speed");
    const from = tablet.lines.length;
    await trucks({ speed: "87 km/h" });
    await tablet.waitFor(new RegExp(`^Update ${id}: .*\\(87 km/h\\)`), from);
    await app.shot("integrations-02-speed");
  });
});
