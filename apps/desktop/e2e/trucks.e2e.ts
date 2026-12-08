// The ETS2 / ATS card (#93): a game folder chosen by hand (Steam is not
// looked at in test mode), our module installed from PADBOARD_SCS_MODULE
// (a development version has no release to download it from), removed,
// the folder forgotten. A fake game: only the program's file.
import { access, mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, afterEach, beforeAll, describe, expect, it } from "vitest";
import { App, literal, t } from "./harness";

let app: App;
let scratch = "";
let game = "";
const plugins = () => join(game, "bin", "linux_x64", "plugins");

beforeAll(async () => {
  scratch = await mkdtemp(join(tmpdir(), "padboard-e2e-trucks-"));
  game = join(scratch, "Euro Truck Simulator 2");
  await mkdir(join(game, "bin", "linux_x64"), { recursive: true });
  await writeFile(join(game, "bin", "linux_x64", "eurotrucks2"), "");
  const module = join(scratch, "padboard-scs.so");
  await writeFile(module, "not a real module");
  app = await App.start("fr", { PADBOARD_SCS_MODULE: module });
});
afterEach(async ({ task }) => {
  if (task.result?.state === "fail") await app?.shot(`FAILED ${task.name}`).catch(() => undefined);
});
afterAll(async () => {
  await app?.stop();
  if (scratch) await rm(scratch, { recursive: true, force: true });
});

const exists = (path: string) =>
  access(path).then(
    () => true,
    () => false,
  );

/** The next folder dialog answers `path`. */
async function answer(path: string) {
  await app.session.execute("window.__padboardE2eDialog = arguments[0];", path);
}

async function cardText() {
  const card = await app.session.find(
    `//section[.//h2[normalize-space(.)=${literal(t("trucks.title"))}]]`,
  );
  return app.session.text(card);
}

async function until(check: (text: string) => boolean, what: string) {
  await app.session.waitUntil(async () => check(await cardText()), what);
}

describe("the ETS2 / ATS card", () => {
  it("finds no game outside Steam at first", async () => {
    await app.session.click(
      await app.session.find(`//button[@title=${literal(t("app.connectionsHint"))}]`),
    );
    await app.session.find("[data-trucks-none]");
  });

  it("refuses a folder without the game", async () => {
    await answer(scratch);
    await app.session.click(await app.session.find("[data-trucks-choose]"));
    await until((s) => s.includes(t("trucks.errors.notAGame")), "the refusal");
  });

  it("lists a game folder chosen by hand", async () => {
    await answer(game);
    await app.session.click(await app.session.find("[data-trucks-choose]"));
    await app.session.find("[data-trucks-game=ets2]");
    const text = await cardText();
    expect(text).toContain(t("trucks.chosen"));
    expect(text).toContain(t("trucks.module.absent"));
  });

  it("installs the module in the game's plugins folder", async () => {
    await app.session.click(await app.session.find("[data-trucks-install]"));
    await until((s) => !s.includes(t("trucks.module.absent")), "the module installed");
    expect(await exists(join(plugins(), "padboard.so"))).toBe(true);
    expect(await cardText()).toContain(t("trucks.waiting").slice(0, 20));
    await app.shot("trucks-01-installed");
  });

  it("removes it, then forgets the folder", async () => {
    await app.session.click(await app.session.find("[data-trucks-remove]"));
    await until((s) => s.includes(t("trucks.module.absent")), "the module removed");
    expect(await exists(plugins())).toBe(false);
    await app.session.click(await app.session.find("[data-trucks-forget]"));
    await app.session.find("[data-trucks-none]");
  });
});
