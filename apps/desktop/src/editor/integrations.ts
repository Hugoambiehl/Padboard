// Integration actions (#40) in the editor: their library entries say
// what each can do (held, active state).
import type { Action, Preset } from "../generated/types";

/** The library entry of an integration action, if this version has it. */
export function integrationPreset(
  presets: readonly Preset[] | null | undefined,
  action: Action,
): Preset | undefined {
  if (action.type !== "integration") return undefined;
  const { integration, action: id } = action.params;
  return (presets ?? []).find(
    (p) =>
      p.action.type === "integration" &&
      p.action.params.integration === integration &&
      p.action.params.action === id,
  );
}

/** The integrations of the library, in order, with their actions. */
export function integrationsOf(presets: readonly Preset[] | null | undefined) {
  const list: { id: string; actions: string[] }[] = [];
  for (const p of presets ?? []) {
    if (p.action.type !== "integration") continue;
    const { integration, action } = p.action.params;
    let entry = list.find((e) => e.id === integration);
    if (!entry) list.push((entry = { id: integration, actions: [] }));
    entry.actions.push(action);
  }
  return list;
}
