// HTTP requests and commands (#37): a secret header kept apart from the
// profiles, a command that runs only once approved on the PC. Simulated
// test mode records them, never sends or runs them.
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { afterAll, afterEach, beforeAll, describe, expect, it } from "vitest";
import { App, FakeTablet } from "./harness";
import { Key } from "./webdriver";

let app: App;
let tablet: FakeTablet;
beforeAll(async () => {
  app = await App.start();
  tablet = await app.connectTablet("e2e-http");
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
}

async function profilesText(): Promise<string> {
  return readFile(join(app.dir, "config", "profiles.json"), "utf8");
}
async function saved(id: string): Promise<Saved> {
  const buttons: Saved[] = JSON.parse(await profilesText()).profiles[0].pages[0].buttons;
  return buttons.find((b) => b.id === id)!;
}
async function until(id: string, check: (b: Saved) => boolean, what: string) {
  await app.session.waitUntil(async () => check(await saved(id)), what);
}

const form = "[data-testid=action-form]";
const field = (name: string) => `${form} [data-field=${name}]`;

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

async function type(selector: string, text: string) {
  const input = await app.session.find(selector);
  await app.typeText(input, text);
  await app.session.chord(Key.Tab);
}

const SECRET = "Bearer e2e-very-secret-token";

describe("HTTP requests", () => {
  it("keep a secret header apart from the profiles", async () => {
    await app.select(0, 1);
    await choose(`${form} > label [data-field=kind], ${form} > label > [data-field=kind]`, "http");
    await until("copy", (b) => b.action.type === "http", "an HTTP request");
    await type(field("url"), "http://127.0.0.1:9/api/services/light/toggle");
    await app.session.click(await app.session.find("[data-add-header]"));
    await type(field("headerName"), "Authorization");
    await app.session.click(await app.session.find("[data-secret-toggle]"));
    await type(field("headerSecret"), SECRET);
    await until(
      "copy",
      (b) => {
        const headers = b.action.params?.headers as { name: string; secretId?: string }[];
        return headers?.[0]?.name === "Authorization" && !!headers[0].secretId;
      },
      "the header saved with a secret id",
    );
    await app.session.find("[data-secret-saved]");
    await app.shot("http-01-form");

    expect(await profilesText()).not.toContain("very-secret");
    expect(await app.readConfigFile("secrets.json")).toContain(SECRET);
    expect(await app.log()).not.toContain("very-secret");

    const from = (await app.actions()).length;
    tablet.press("copy");
    await app.session.waitUntil(
      async () => (await app.actions()).slice(from).some((a) => a.type === "http"),
      "the request recorded",
    );
    expect(JSON.stringify(await app.actions())).not.toContain("very-secret");
  });
});

describe("commands", () => {
  it("run only once approved on the PC", async () => {
    await app.select(0, 2);
    await choose(
      `${form} > label [data-field=kind], ${form} > label > [data-field=kind]`,
      "command",
    );
    await until("paste", (b) => b.action.type === "command", "a command");
    await type(field("program"), "echo");
    await app.session.click(await app.session.find("[data-add-arg]"));
    await type(field("arg"), "a b; rm -rf x");
    await until(
      "paste",
      (b) => (b.action.params?.args as string[] | undefined)?.[0] === "a b; rm -rf x",
      "the argument saved whole",
    );
    await app.session.find("[data-pending-commands]");
    await app.shot("command-01-pending");

    let from = tablet.lines.length;
    tablet.press("paste");
    await tablet.waitFor(/^Error from the PC: ActionFailed .*not been approved/, from);
    expect((await app.actions()).some((a) => a.type === "command")).toBe(false);

    await app.session.click(await app.session.find("[data-approve]"));
    await app.session.waitUntil(
      async () => (await app.session.findAll("[data-pending-commands]")).length === 0,
      "the notice gone once approved",
    );
    expect(await app.readConfigFile("command-approvals.json")).toContain("approved");
    from = (await app.actions()).length;
    tablet.press("paste");
    await app.session.waitUntil(
      async () => (await app.actions()).slice(from).some((a) => a.type === "command"),
      "the command recorded",
    );

    // Changed: approved no more.
    await type(field("program"), "2");
    await app.session.find("[data-pending-commands]");
  });
});
