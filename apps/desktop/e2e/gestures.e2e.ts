// Held hotkeys, long presses and double taps (#36): set up in the
// inspector, told apart on the PC from the fake tablet's presses and
// releases.
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { afterAll, afterEach, beforeAll, describe, expect, it } from "vitest";
import { App, FakeTablet } from "./harness";

let app: App;
let tablet: FakeTablet;
beforeAll(async () => {
  app = await App.start();
  tablet = await app.connectTablet("e2e-gestures");
});
afterEach(async ({ task }) => {
  if (task.result?.state === "fail") await app?.shot(`FAILED ${task.name}`).catch(() => undefined);
});
afterAll(async () => {
  await app?.stop();
});

interface Saved {
  id: string;
  action: { type: string; params?: Record<string, unknown> };
  longPress?: { type: string };
  doubleTap?: { type: string };
}

/** The saved "copy" button (cell 0,1 of the demo: Ctrl + C). */
async function copy(): Promise<Saved> {
  const text = await readFile(join(app.dir, "config", "profiles.json"), "utf8");
  const buttons: Saved[] = JSON.parse(text).profiles[0].pages[0].buttons;
  return buttons.find((b) => b.id === "copy")!;
}

async function saved(check: (b: Saved) => boolean, what: string) {
  await app.session.waitUntil(async () => check(await copy()), what);
}

/** The kind field of a second action's form. */
const kind = (gesture: string) => {
  const form = `[data-testid=gesture-${gesture}]`;
  return `${form} > label [data-field=kind], ${form} > label > [data-field=kind]`;
};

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

async function disabled(selector: string): Promise<boolean> {
  const el = await app.session.find(selector);
  return app.session.execute<boolean>("return arguments[0].disabled;", el);
}

/** Waits until the recorded actions after `from` are `types`. */
async function recorded(from: number, types: string[], what: string) {
  await app.session.waitUntil(
    async () => (await app.actions()).slice(from).length >= types.length,
    what,
  );
  expect((await app.actions()).slice(from).map((a) => a.type)).toEqual(types);
}

describe("button gestures", () => {
  it("hold a hotkey while the finger is down", async () => {
    await app.select(0, 1);
    await app.session.click(await app.session.find("[data-field=hold]"));
    await saved((b) => b.action.params?.hold === true, "hold mode saved");
    await app.session.find("[data-mark=hold]");
    expect(await disabled("[data-add=longPress]")).toBe(true);
    expect(await disabled("[data-add=doubleTap]")).toBe(true);
    await app.shot("gestures-01-hold");

    const from = (await app.actions()).length;
    tablet.hold("copy", 400);
    await tablet.waitFor(/^Released copy$/);
    await recorded(from, ["keyDown", "keyDown", "keyUp", "keyUp"], "keys down then up");
    const keys = (await app.actions()).slice(from).map((a) => (a.params as never)["key"]);
    expect(keys).toEqual(["ControlLeft", "KeyC", "KeyC", "ControlLeft"]);
  });

  it("run a long press and a double tap besides the tap", async () => {
    await app.session.click(await app.session.find("[data-field=hold]"));
    await saved((b) => b.action.params?.hold === undefined, "hold mode off, not written");

    await app.session.click(await app.session.find("[data-add=longPress]"));
    await saved((b) => b.longPress?.type === "hotkey", "a long press added");
    // Its hotkey editor sits low in the inspector: nothing in it may make
    // the whole page taller than the window (it then scrolled as a whole).
    await app.session.find(`[data-testid=gesture-longPress] select`);
    expect(
      await app.session.execute<number>(
        "return document.documentElement.scrollHeight - innerHeight;",
      ),
    ).toBe(0);
    await choose(kind("longPress"), "lock");
    await saved((b) => b.longPress?.type === "lock", "the long press locks");
    await app.session.click(await app.session.find("[data-add=doubleTap]"));
    await choose(kind("doubleTap"), "media");
    await saved((b) => b.doubleTap?.type === "media", "the double tap plays media");
    expect(await disabled("[data-field=hold]")).toBe(true);
    await app.session.find("[data-mark=longPress]");
    await app.session.find("[data-mark=doubleTap]");
    await app.shot("gestures-02-second-actions");

    let from = (await app.actions()).length;
    const lines = tablet.lines.length;
    tablet.hold("copy", 800);
    await recorded(from, ["lock"], "the long press");
    await tablet.waitFor(/^Released copy$/, lines);

    from = (await app.actions()).length;
    tablet.double("copy");
    await recorded(from, ["media"], "the double tap");

    from = (await app.actions()).length;
    tablet.press("copy");
    await recorded(from, ["hotkey"], "the tap, once the double tap window is over");
  });

  it("remove a second action", async () => {
    await app.session.click(await app.session.find("[data-gesture=longPress] [data-remove]"));
    await saved((b) => b.longPress === undefined && !!b.doubleTap, "the long press removed");
    await app.session.find("[data-add=longPress]");
  });

  it("press and hold a game controller button", async () => {
    await app.session.click(await app.session.find("[data-gesture=doubleTap] [data-remove]"));
    await saved((b) => !b.longPress && !b.doubleTap, "the double tap removed");
    await choose("[data-field=kind]", "gamepad");
    await saved((b) => b.action.type === "gamepad", "a game controller button");
    await choose("[data-field=button]", "y");
    await saved((b) => b.action.params?.button === "y", "button Y");

    let from = (await app.actions()).length;
    tablet.press("copy");
    await recorded(from, ["gamepad"], "a tap");

    await app.session.click(await app.session.find("[data-field=hold]"));
    await saved((b) => b.action.params?.hold === true, "hold mode saved");
    await app.session.find("[data-mark=hold]");
    await app.shot("gestures-02-gamepad");
    from = (await app.actions()).length;
    tablet.hold("copy", 400);
    await tablet.waitFor(/^Released copy$/);
    await recorded(from, ["padDown", "padUp"], "the button down then up");
    const buttons = (await app.actions()).slice(from).map((a) => (a.params as never)["button"]);
    expect(buttons).toEqual(["y", "y"]);
  });
});
