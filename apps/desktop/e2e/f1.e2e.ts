// The F1 25 card (#40) in simulated test mode: nothing listened to, the
// settings checked and saved. The listener and the relay are tested on
// real sockets in Rust (integrations/f1/tests.rs).
import { afterAll, afterEach, beforeAll, describe, expect, it } from "vitest";
import { App, literal, t } from "./harness";

let app: App;

beforeAll(async () => {
  app = await App.start("fr");
});
afterEach(async ({ task }) => {
  if (task.result?.state === "fail") await app?.shot(`FAILED ${task.name}`).catch(() => undefined);
});
afterAll(async () => {
  await app?.stop();
});

const CARD = `//section[.//h2[normalize-space(.)=${literal(t("f1.title"))}]]`;

async function cardText() {
  return app.session.property<string>(await app.session.find(CARD), "textContent");
}

async function until(check: (text: string) => boolean, what: string) {
  await app.session.waitUntil(async () => check(await cardText()), what);
}

async function config() {
  return JSON.parse(await app.readConfigFile("f1.json"));
}

describe("the F1 25 card", () => {
  it("starts off, with the game's settings", async () => {
    await app.session.click(
      await app.session.find(`//button[@title=${literal(t("app.connectionsHint"))}]`),
    );
    await until((s) => s.includes(t("f1.status.off")), "the card");
    await app.session.execute("arguments[0].scrollIntoView()", await app.session.find(CARD));
    const text = await cardText();
    expect(text).toContain(t("f1.simulated"));
    expect(text).toContain("127.0.0.1");
    expect(
      await app.session.property<string>(await app.session.find("[data-f1-port]"), "value"),
    ).toBe("20777");
    await app.shot("f1 card");
  });

  it("is turned on and saved", async () => {
    await app.session.click(await app.session.find("[data-f1-enabled]"));
    await app.session.waitUntil(
      async () => (await config().catch(() => ({}))).enabled === true,
      "enabled saved",
    );
  });

  it("refuses a relay to its own port", async () => {
    await app.fill(await app.session.find("[data-f1-forward]"), "20777");
    await app.session.click(await app.session.find("[data-f1-save]"));
    await until((s) => s.includes(t("f1.errors.forwardLoop")), "the loop refused");
    await app.fill(await app.session.find("[data-f1-forward]"), "20778, abc");
    await app.session.click(await app.session.find("[data-f1-save]"));
    await until((s) => s.includes(t("f1.errors.port")), "a bad port refused");
    expect((await config()).forward).toEqual([]);
    // Right under the buttons, in view (test plan 41: further down it
    // was out of sight and « Enregistrer » seemed to do nothing).
    const placed = await app.session.execute<{ follows: boolean; visible: boolean }>(
      `const error = document.querySelector("[data-f1-error]");
       const save = document.querySelector("[data-f1-save]");
       const r = error.getBoundingClientRect();
       return {
         follows: error.previousElementSibling === save.parentElement,
         visible: r.top >= 0 && r.bottom <= window.innerHeight,
       };`,
    );
    expect(placed).toEqual({ follows: true, visible: true });
    await app.shot("f1 card error");
  });

  it("clears the error on « Annuler » and when typing again", async () => {
    const errorShown = () =>
      app.session.execute<boolean>(`return document.querySelector("[data-f1-error]") !== null;`);
    // Test plan 41 with rc.4: the red message stayed after « Annuler ».
    expect(await errorShown()).toBe(true);
    await app.session.click(await app.session.find("[data-f1-cancel]"));
    await app.session.waitUntil(async () => !(await errorShown()), "error gone on cancel");
    expect(
      await app.session.property<string>(await app.session.find("[data-f1-forward]"), "value"),
    ).toBe("");
    await app.fill(await app.session.find("[data-f1-forward]"), "abc");
    await app.session.click(await app.session.find("[data-f1-save]"));
    await until((s) => s.includes(t("f1.errors.port")), "a bad port refused again");
    await app.fill(await app.session.find("[data-f1-forward]"), "20778");
    await app.session.waitUntil(async () => !(await errorShown()), "error gone when typing");
    expect((await config()).forward).toEqual([]);
  });

  it("saves the relay ports", async () => {
    await app.fill(await app.session.find("[data-f1-forward]"), "20778, 20779");
    await app.session.click(await app.session.find("[data-f1-save]"));
    await app.session.waitUntil(
      async () => (await config()).forward?.join(",") === "20778,20779",
      "relay saved",
    );
    const file = await config();
    expect(file).toMatchObject({ enabled: true, port: 20777, forward: [20778, 20779] });
    expect(await cardText()).not.toContain(t("f1.errors.port"));
    await app.shot("f1 card saved");
  });

  it("receives the broadcast only when asked", async () => {
    expect((await config()).broadcast ?? false).toBe(false);
    expect(await cardText()).toContain(t("f1.aeternum"));
    await app.session.click(await app.session.find("[data-f1-broadcast]"));
    await app.session.click(await app.session.find("[data-f1-save]"));
    await app.session.waitUntil(async () => (await config()).broadcast === true, "broadcast saved");
    expect(await config()).toMatchObject({ enabled: true, forward: [20778, 20779] });
  });
});
