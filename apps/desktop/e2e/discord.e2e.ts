// The Discord card (#92) in simulated test mode: no connection to
// Discord, the application saved (secret never shown back), edited and
// forgotten. The session itself is tested against a fake Discord in Rust
// (integrations/discord/tests.rs).
import { afterAll, afterEach, beforeAll, describe, expect, it } from "vitest";
import { App, literal, t } from "./harness";

const CLIENT = "1447000000000000000";
const SECRET = "e2e-secret-value";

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

async function cardText() {
  const card = await app.session.find(
    `//section[.//h2[normalize-space(.)=${literal(t("discord.title"))}]]`,
  );
  return app.session.text(card);
}

async function until(check: (text: string) => boolean, what: string) {
  await app.session.waitUntil(async () => check(await cardText()), what);
}

describe("the Discord card", () => {
  it("guides the creation of the application", async () => {
    await app.session.click(
      await app.session.find(`//button[@title=${literal(t("app.connectionsHint"))}]`),
    );
    await until((s) => s.includes(t("discord.status.notSetUp")), "the first step");
    const card = await app.session.find(
      `//section[.//h2[normalize-space(.)=${literal(t("discord.title"))}]]`,
    );
    await app.session.execute("arguments[0].scrollIntoView()", card);
    const text = await app.session.property<string>(card, "textContent");
    expect(text).toContain(t("discord.steps.portal"));
    expect(text).toContain("http://localhost");
    await app.shot("discord card first step");
  });

  it("refuses what is not an application id", async () => {
    await app.fill(await app.session.find("[data-discord-client-id]"), "abc");
    await app.fill(await app.session.find("[data-discord-secret]"), SECRET);
    const save = await app.session.find("[data-discord-save]");
    expect(await app.session.property<boolean>(save, "disabled")).toBe(true);
  });

  it("saves the application, the secret only in its file", async () => {
    await app.fill(await app.session.find("[data-discord-client-id]"), CLIENT);
    await app.session.click(await app.session.find("[data-discord-save]"));
    await until((s) => s.includes(t("discord.simulated")), "saved");
    expect(await cardText()).not.toContain(SECRET);
    const file = JSON.parse(await app.readConfigFile("discord.json"));
    expect(file.clientId).toBe(CLIENT);
    expect(file.secret).toBe(SECRET);
    await app.shot("discord card saved");
  });

  it("keeps the secret when editing without typing one", async () => {
    await app.session.click(await app.session.find("[data-discord-edit]"));
    const secret = await app.session.find("[data-discord-secret]");
    expect(await app.session.property<string>(secret, "value")).toBe("");
    expect(await app.session.property<string>(secret, "placeholder")).toBe(
      t("discord.secretSaved"),
    );
    await app.session.click(await app.session.find("[data-discord-save]"));
    await until((s) => s.includes(t("discord.simulated")), "saved again");
    expect(JSON.parse(await app.readConfigFile("discord.json")).secret).toBe(SECRET);
  });

  it("forgets the application", async () => {
    await app.session.click(await app.session.find("[data-discord-forget]"));
    await until((s) => s.includes(t("discord.status.notSetUp")), "forgotten");
    const file = JSON.parse(await app.readConfigFile("discord.json"));
    expect(file.secret).toBeUndefined();
    expect(file.clientId).toBe("");
  });
});
