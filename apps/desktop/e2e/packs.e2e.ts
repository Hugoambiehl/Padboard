// Packs (#38): a built-in pack imported as a new profile, a page exported to
// a file and imported back, its program waiting for the PC's approval. The
// native file dialogs are answered through `src/editor/fileDialog.ts`.
import { readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { afterAll, afterEach, beforeAll, describe, expect, it } from "vitest";
import { App, FakeTablet, t, withText } from "./harness";

let app: App;
let tablet: FakeTablet;
beforeAll(async () => {
  app = await App.start();
  tablet = await app.connectTablet("e2e-packs");
});
afterEach(async ({ task }) => {
  if (task.result?.state === "fail") await app?.shot(`FAILED ${task.name}`).catch(() => undefined);
});
afterAll(async () => {
  await app?.stop();
});

const profileMenu = () => app.session.find(`//button[@aria-haspopup='menu']`);

/** The next file dialog answers `path` (`src/editor/fileDialog.ts`). */
async function answerDialog(path: string) {
  await app.session.execute("window.__padboardE2eDialog = arguments[0];", path);
}

interface Button {
  id: string;
  row: number;
  col: number;
  label: string;
  action: { type: string; params?: Record<string, unknown> };
}
interface Profile {
  id: string;
  name: string;
  pages: { id: string; name: string; buttons: Button[] }[];
  apps?: { program: string }[];
}
async function profiles(): Promise<Profile[]> {
  return JSON.parse(await app.readConfigFile("profiles.json")).profiles;
}

describe("packs", () => {
  it("imports a built-in pack as a new profile", async () => {
    await app.session.click(await profileMenu());
    await app.session.click(await app.session.find("[data-pack-open]"));
    await app.session.find("[data-pack-dialog]");
    await app.shot("packs-01-list");
    // Aeternum's linked game is a suggestion: offered unticked.
    await app.session.click(await app.session.find("[data-builtin-pack=aeternum]"));
    await app.session.find("[data-pack-apps] input:not(:checked)");
    await app.session.click(await app.session.find("[data-pack-import]"));
    await app.session.gone("[data-pack-dialog]");
    await app.session.find(withText(`${t("profiles.label")} Project Aeternum`, "button"));
    // Four long page names: the tabs, « + » and the grid size stay on one
    // line (they used to wrap).
    const rows = await app.session.execute<number[]>(
      `const top = (el) => Math.round(el.getBoundingClientRect().top + el.offsetHeight / 2);
       return [
         top(document.querySelector("[data-page-tabs] [role=tab]")),
         top(document.querySelector('[aria-label="${t("pages.add")}"]')),
         top(document.querySelector("[data-grid-size-menu] button")),
       ];`,
    );
    expect(new Set(rows).size, `centres ${rows.join(", ")}`).toBe(1);
    await app.shot("packs-01b-aeternum");
    await app.session.waitUntil(
      async () => (await profiles()).some((p) => p.name === "Project Aeternum"),
      "saved",
    );
    expect((await profiles()).find((p) => p.name === "Project Aeternum")!.apps ?? []).toEqual([]);
    await app.session.click(await profileMenu());
    await app.session.click(await app.session.find("[data-pack-open]"));
    await app.session.click(await app.session.find("[data-builtin-pack=trucks]"));
    await app.session.find("[data-pack-summary]");
    expect(await app.session.text(await app.session.find("[data-pack-setup]"))).toContain(
      "Euro Truck Simulator 2 / American Truck Simulator",
    );
    await app.session.find("[data-pack-apps] input:checked");
    expect(await app.session.findAll("[data-pack-approvals]")).toHaveLength(0);
    await app.shot("packs-02-summary");
    await app.session.click(await app.session.find("[data-pack-import]"));
    await app.session.gone("[data-pack-dialog]");
    await app.session.find(withText(`${t("profiles.label")} ETS2 / ATS`, "button"));
    await app.expectCell(0, 0, "Clignotant gauche");
    await app.shot("packs-03-imported");

    await app.session.waitUntil(
      async () => (await profiles()).some((p) => p.name === "ETS2 / ATS"),
      "saved",
    );
    const trucks = (await profiles()).find((p) => p.name === "ETS2 / ATS")!;
    expect(trucks.id).not.toBe("trucks");
    expect(trucks.apps?.map((a) => a.program)).toContain("eurotrucks2.exe");
    const horn = trucks.pages[0]!.buttons.find((b) => b.label === "Klaxon")!;
    // Through the game module (#93), never a shortcut.
    expect(horn.action).toEqual({
      type: "integration",
      params: { integration: "trucks", action: "horn", hold: true },
    });
    expect(trucks.pages.map((p) => p.name)).toEqual(["Conduite", "Tableau de bord"]);
  });

  it("exports a page, then imports it back with its program held for approval", async () => {
    // Back to the demo profile, then export its page.
    await app.session.click(await profileMenu());
    await app.clickText("Démo", "button");
    await app.session.find(withText(`${t("profiles.label")} Démo`, "button"));
    await app.session.gone("[role=menu]");
    const file = join(app.dir, "demo.padboard.json");
    await answerDialog(file);
    await app.clickLabel(t("pages.menu"));
    await app.session.click(await app.session.find("[data-page-export]"));
    await app.session.waitUntil(
      async () => (await readFile(file, "utf8").catch(() => "")).includes('"kind": "page"'),
      "the pack written",
    );

    // Someone edits it: a program and a site, a new page name.
    const pack = JSON.parse(await readFile(file, "utf8"));
    pack.page.name = "Importée";
    pack.page.buttons[0].label = "Script";
    pack.page.buttons[0].action = { type: "open", params: { target: "/opt/tools/run.sh" } };
    pack.page.buttons[1].label = "Site";
    pack.page.buttons[1].action = { type: "open", params: { target: "https://example.org" } };
    await writeFile(file, JSON.stringify(pack));

    await app.session.click(await profileMenu());
    await app.session.click(await app.session.find("[data-pack-open]"));
    await answerDialog(file);
    await app.session.click(await app.session.find("[data-pack-file]"));
    const approvals = await app.session.find("[data-pack-approvals]");
    expect(await app.session.text(approvals)).toContain("/opt/tools/run.sh");
    expect(await app.session.text(await app.session.find("[data-pack-listed]"))).toContain(
      "https://example.org",
    );
    await app.shot("packs-04-file-summary");
    await app.session.click(await app.session.find("[data-pack-import]"));
    await app.session.gone("[data-pack-dialog]");
    // The new page opens in the editor.
    await app.expectCell(0, 0, "Script");

    await app.session.waitUntil(
      async () => (await profiles())[0]!.pages.some((p) => p.name === "Importée"),
      "saved",
    );
    const page = (await profiles())[0]!.pages.find((p) => p.name === "Importée")!;
    const script = page.buttons.find((b) => b.label === "Script")!;
    const site = page.buttons.find((b) => b.label === "Site")!;
    expect(script.id).not.toBe(pack.page.buttons[0].id);

    // The program waits for the PC's approval; the site does not.
    expect(await app.readConfigFile("command-approvals.json")).toContain("packOpens");
    const from = tablet.lines.length;
    tablet.press(script.id);
    await tablet.waitFor(/not been approved/, from);
    let actions = (await app.actions()).length;
    tablet.press(site.id);
    await app.session.waitUntil(
      async () => (await app.actions()).slice(actions).some((a) => a.type === "open"),
      "the site opened",
    );

    await app.select(script.row, script.col);
    await app.session.find("[data-pending-commands]");
    await app.shot("packs-05-pending");
    await app.session.click(await app.session.find("[data-approve]"));
    await app.session.waitUntil(
      async () => (await app.session.findAll("[data-pending-commands]")).length === 0,
      "approved",
    );
    expect(await app.readConfigFile("command-approvals.json")).not.toContain("packOpens");
    actions = (await app.actions()).length;
    tablet.press(script.id);
    await app.session.waitUntil(
      async () => (await app.actions()).slice(actions).some((a) => a.type === "open"),
      "the program started once approved",
    );
  });
});
