// What the UI says about a failed action: the translated code, and for an
// HTTP request the status it answered ("404 Not Found"), never the address.
import type { ActionOutcome } from "../types/status";

type Translate = (key: string, params?: Record<string, unknown>) => string;

export function outcomeError(t: Translate, outcome: Extract<ActionOutcome, { status: "error" }>) {
  if (outcome.code === "httpStatus" && outcome.httpStatus) {
    return t("activity.errors.httpStatus", { status: outcome.httpStatus });
  }
  return t(`activity.errors.${outcome.code === "httpStatus" ? "failed" : outcome.code}`);
}
