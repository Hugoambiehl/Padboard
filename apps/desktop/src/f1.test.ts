import { describe, expect, it } from "vitest";
import { dot, parsePort, parsePorts, statusKey } from "./f1";

describe("F1 card", () => {
  it("reads ports", () => {
    expect(parsePort(" 20777 ")).toBe(20777);
    expect(parsePort("80")).toBeNull();
    expect(parsePort("70000")).toBeNull();
    expect(parsePort("20 777")).toBeNull();
    expect(parsePorts("")).toEqual([]);
    expect(parsePorts("20778, 20779;20780")).toEqual([20778, 20779, 20780]);
    expect(parsePorts("20778, abc")).toBeNull();
  });

  it("names the status", () => {
    expect(statusKey({ state: "receiving", format: 2025, supported: true })).toBe("receiving");
    expect(statusKey({ state: "receiving", format: 2024, supported: false })).toBe("otherFormat");
    expect(statusKey({ state: "portBusy" })).toBe("portBusy");
    expect(dot({ state: "portBusy" })).toBe("bg-cat-red");
    expect(dot({ state: "receiving", format: 2025, supported: true })).toBe("bg-cat-teal");
  });
});
