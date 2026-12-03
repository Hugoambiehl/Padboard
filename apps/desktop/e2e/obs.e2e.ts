// OBS scene lists in the editor (issue #13): OBS (the fake-obs example)
// starts after the editor loaded, then scenes change while it is connected.
// The app reaches it for real (PADBOARD_TEST_OBS=1), not through state.json.
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { isDeepStrictEqual } from "node:util";
import { afterAll, afterEach, beforeAll, describe, it } from "vitest";
import { App, type FakeObs, type FakeTablet, freePort } from "./harness";

let app: App;
let obs: FakeObs;
let obsPort: number;
let tablet: FakeTablet;
beforeAll(async () => {
  obsPort = await freePort();
  // Nothing listens on that port yet: OBS is "closed" when the editor loads.
  app = await App.start(
    "fr",
    { PADBOARD_TEST_OBS: "1" },
    { "obs.json": { version: 1, enabled: true, host: "127.0.0.1", port: obsPort } },
  );
});
afterEach(async ({ task }) => {
  if (task.result?.state === "fail") await app?.shot(`FAILED ${task.name}`).catch(() => undefined);
});
afterAll(async () => {
  await app?.stop();
});

const form = "[data-testid=action-form]";
const field = (name: string) =>
  `${form} > label [data-field=${name}], ${form} > label > [data-field=${name}]`;

/** Same as in actions.e2e.ts: WebKitWebDriver does not fire `change` on a click. */
async function choose(selector: string, value: string) {
  const select = await app.session.find(selector);
  const ok = await app.session.execute<boolean>(
    `const [el, v] = arguments;
     if (![...el.options].some((o) => o.value === v)) return false;
     el.value = v;
     el.dispatchEvent(new Event("change", { bubbles: true }));
     return true;`,
    select,
    value,
  );
  if (!ok) throw new Error(`no option ${value} in ${selector}`);
}

/** The names offered by a list field, or null while it is a text field. */
function options(name = "target"): Promise<string[] | null> {
  return app.session.execute<string[] | null>(
    `const el = document.querySelector(arguments[0]);
     return el && el.tagName === "SELECT"
       ? [...el.options].map((o) => o.value).filter(Boolean)
       : null;`,
    field(name),
  );
}
const scenes = () => options("target");

async function expectOptions(name: string, expected: string[]) {
  let last: string[] | null = null;
  try {
    await app.session.waitUntil(
      async () => {
        last = await options(name);
        return JSON.stringify(last) === JSON.stringify(expected);
      },
      `the ${name} list should be ${JSON.stringify(expected)}`,
    );
  } catch (e) {
    throw new Error(`${(e as Error).message}; it is ${JSON.stringify(last)}`, { cause: e });
  }
}

type SavedButton = { id: string; row: number; col: number; action: { params?: object } };
async function savedButton(row: number, col: number): Promise<SavedButton | undefined> {
  const text = await readFile(join(app.dir, "config", "profiles.json"), "utf8");
  return (JSON.parse(text).profiles[0].pages[0].buttons as SavedButton[]).find(
    (b) => b.row === row && b.col === col,
  );
}

async function expectScenes(expected: string[], timeout = 5000) {
  let last: string[] | null = null;
  try {
    await app.session.waitUntil(
      async () => {
        last = await scenes();
        return JSON.stringify(last) === JSON.stringify(expected);
      },
      `the scene list should be ${JSON.stringify(expected)}`,
      timeout,
    );
  } catch (e) {
    throw new Error(`${(e as Error).message}; it is ${JSON.stringify(last)}`, { cause: e });
  }
}

describe("OBS scene list", () => {
  it("fills when OBS starts after the editor loaded", async () => {
    await app.select(0, 1);
    await choose(field("kind"), "obs");
    await choose(field("command"), "set_scene");
    // OBS not running: the name would be typed.
    if ((await scenes()) !== null) throw new Error("the target should be a text field");
    // OBS starts: 207 for 4 s, as while it loads its scene collection.
    obs = await app.startObs(obsPort, ["Jeu", "Pause"], 4, ["CamA", "CamB"]);
    // The app retries every 3 s; no reload of the editor. While OBS loads it
    // only asks GetVersion, then leaves (issue #14).
    await obs.waitFor(/^not ready GetVersion/, 0, 10_000);
    // Loaded: checked once, subscribed to nothing.
    const check = await obs.waitFor(/^request GetVersion/, 0, 15_000);
    const loaded = obs.lines.indexOf(check);
    if (obs.lines[loaded - 1] !== "identified subscriptions=0") {
      throw new Error(`the check should subscribe to nothing:\n${obs.lines.join("\n")}`);
    }
    // The real session 10 s later, the mute states in one batch.
    await obs.waitFor(/^identified subscriptions=206/, loaded, 15_000);
    await expectScenes(["Jeu", "Pause"]);
    const asked = obs.lines.slice(
      0,
      obs.lines.findIndex((l) => l === "identified subscriptions=206"),
    );
    const early = asked.filter((l) => /^(request|not ready) /.test(l) && !/ GetVersion$/.test(l));
    if (early.length > 0) throw new Error(`asked OBS before it finished starting: ${early}`);
    await obs.waitFor(/^batch 1/, loaded);
    await app.shot("90-obs-scenes");
  });

  it("follows a scene created then renamed in OBS", async () => {
    await obs.command("create Discussion");
    await expectScenes(["Jeu", "Pause", "Discussion"]);
    await obs.command("rename Pause Repos");
    await expectScenes(["Jeu", "Repos", "Discussion"]);
    await obs.command("remove Jeu");
    await expectScenes(["Repos", "Discussion"]);
  });

  it("saves a scene picked in the list", async () => {
    await choose(field("target"), "Repos");
    await app.session.waitUntil(async () => {
      const text = await readFile(join(app.dir, "config", "profiles.json"), "utf8");
      const copy = JSON.parse(text).profiles[0].pages[0].buttons.find(
        (b: { id: string }) => b.id === "copy",
      );
      return copy?.action?.params?.target === "Repos";
    }, "the scene saved");
  });

  it("shows and hides a source, and follows OBS", async () => {
    // Another button: an OBS source in scene "Repos".
    await app.select(0, 2);
    await choose(field("kind"), "obs");
    await choose(field("command"), "source_visibility");
    await app.session.find(`[data-source-visibility-hint]`);
    await expectOptions("scene", ["Repos", "Discussion"]);
    await choose(field("scene"), "Repos");
    await expectOptions("target", ["CamA", "CamB"]);
    await choose(field("target"), "CamB");
    await choose(field("mode"), "show");
    let id = "";
    let saved = "";
    const expected = {
      type: "obs",
      params: { command: "source_visibility", target: "CamB", scene: "Repos", mode: "show" },
    };
    try {
      await app.session.waitUntil(async () => {
        const b = await savedButton(0, 2);
        id = b?.id ?? "";
        saved = JSON.stringify(b?.action);
        return isDeepStrictEqual(b?.action, expected);
      }, "the source saved");
    } catch (e) {
      throw new Error(`${(e as Error).message}: ${saved}`, { cause: e });
    }
    await app.shot("91-obs-source");

    // CamB is hidden: the resting look. A press shows it in OBS, and the
    // button turns active with « Visible ».
    tablet = await app.connectTablet("e2e-obs");
    const from = tablet.lines.length;
    tablet.press(id);
    await obs.waitFor(/^item Repos CamB true$/);
    // The tablet text comes from the PC's language (`locale.rs`): "Visible" in both.
    await tablet.waitFor(new RegExp(`^Update ${id}: .* active .*\\(Visible\\)`), from);
    // Hidden from OBS itself (its eye): the button follows.
    let mark = tablet.lines.length;
    await obs.command("toggle Repos CamB");
    await tablet.waitFor(new RegExp(`^Update ${id}: "[^"]*" ?$`), mark);
    // Toggle: shown again.
    await choose(field("mode"), "toggle");
    await app.session.waitUntil(
      async () =>
        !JSON.stringify((await savedButton(0, 2))?.action).includes('"mode"') ||
        JSON.stringify((await savedButton(0, 2))?.action).includes('"toggle"'),
      "the mode saved",
    );
    mark = obs.lines.length;
    tablet.press(id);
    await obs.waitFor(/^item Repos CamB true$/, mark);
  });

  it("lists a source added in OBS", async () => {
    await obs.command("add Repos CamC");
    await expectOptions("target", ["CamC", "CamA", "CamB"]);
  });

  it("dims a button whose source is gone", async () => {
    const id = (await savedButton(0, 2))!.id;
    const mark = tablet.lines.length;
    await obs.command("remove Repos");
    await tablet.waitFor(new RegExp(`^Update ${id}: .*unavailable`), mark);
  });
});
