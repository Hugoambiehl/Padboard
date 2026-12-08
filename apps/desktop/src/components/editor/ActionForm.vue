<script setup lang="ts">
import { computed, ref } from "vue";
import { useI18n } from "vue-i18n";
import { open as pickPath } from "@tauri-apps/plugin-dialog";
import { AppWindow, ChevronDown, ChevronUp, FileText, FolderOpen, Plus, X } from "lucide-vue-next";
import HotkeyEditor from "./HotkeyEditor.vue";
import DraftInput from "./DraftInput.vue";
import ObsNamePicker from "./ObsNamePicker.vue";
import HttpForm from "./HttpForm.vue";
import CommandForm from "./CommandForm.vue";
import AppPicker from "./AppPicker.vue";
import { isWindows } from "../../editor/keys";
import { useEditor } from "../../composables/useEditor";
import { useObs } from "../../composables/useObs";
import { useLibrary } from "../../composables/useLibrary";
import { screenNote } from "../../editor/screenSupport";
import { defaultAction, ACTION_KINDS, type ActionKind } from "../../editor/actionDefaults";
import { integrationsOf } from "../../editor/integrations";
import { appIcon, appSuggestion } from "../../editor/appSuggestion";
import type { InstalledApp } from "../../commands";
import type { Action, MultiStep } from "../../generated/types";

// Edits one action; recursive for the steps of a multi action (which cannot
// contain multi actions). `commit` tells the parent to close the undo entry
// (a choice in a list), as opposed to typing (merged into one entry).
const props = defineProps<{
  action: Action;
  allowMulti?: boolean;
  /** A long press or double tap: never the second screen. */
  secondary?: boolean;
  testid?: string;
}>();
const emit = defineEmits<{
  change: [action: Action, commit: boolean];
  /** A program was picked: a label and an icon for the button. */
  suggest: [suggestion: { label: string; icon: string }];
}>();
const { t } = useI18n();
const { editedProfile } = useEditor();
const { info: obs } = useObs();

const { presets } = useLibrary();
/** The second screen is offered only where the PC has a picture source (it
 *  is then in the library), and never as a step of a multi action. */
const secondScreen = computed(
  () =>
    props.action.type === "secondScreen" ||
    (props.allowMulti &&
      !props.secondary &&
      (presets.value ?? []).some((p) => p.id === "secondScreen")),
);
/** What this PC can do for the second screen (unavailable, mirror). */
const secondScreenNote = computed(() =>
  screenNote((presets.value ?? []).find((p) => p.id === "secondScreen")?.screen),
);
/** The virtual game controller, where the library lists it (#41). */
const gamepad = computed(
  () => props.action.type === "gamepad" || (presets.value ?? []).some((p) => p.id === "gamepad"),
);
/** Windows: ViGEmBus not installed, or removed until the next restart. */
const gamepadUnavailable = computed(
  () => (presets.value ?? []).find((p) => p.id === "gamepad")?.gamepadUnavailable,
);
const kinds = computed(() =>
  ACTION_KINDS.filter(
    (k) =>
      (props.allowMulti || k !== "multi") &&
      (k !== "secondScreen" || secondScreen.value) &&
      (k !== "gamepad" || gamepad.value),
  ),
);
/** Integrations (#40) and their actions, from the library. */
const integrations = computed(() => integrationsOf(presets.value));
const integrationActions = computed(() =>
  props.action.type === "integration"
    ? (integrations.value.find(
        (i) => i.id === (props.action.params as { integration: string }).integration,
      )?.actions ?? [])
    : [],
);
function setIntegration(id: string) {
  const first = integrations.value.find((i) => i.id === id)?.actions[0] ?? "";
  change({ type: "integration", params: { integration: id, action: first } });
}
const padButtons = [
  "a",
  "b",
  "x",
  "y",
  "leftBumper",
  "rightBumper",
  "leftTrigger",
  "rightTrigger",
  "dpadUp",
  "dpadDown",
  "dpadLeft",
  "dpadRight",
  "start",
  "back",
  "guide",
  "leftStick",
  "rightStick",
] as const;

function change(action: Action, commit = true) {
  emit("change", action, commit);
}

function setKind(kind: ActionKind) {
  if (kind !== props.action.type) change(defaultAction(kind));
}

/** Changes some params of the current action. */
function params(patch: Record<string, unknown>, commit = true) {
  const current = props.action;
  if (current.type === "lock" || current.type === "secondScreen" || current.type === "unsupported")
    return;
  change({ type: current.type, params: { ...current.params, ...patch } } as Action, commit);
}

const pages = computed(() => editedProfile.value?.pages ?? []);
const folders = computed(() => editedProfile.value?.folders ?? []);

const OBS_COMMANDS = [
  "set_scene",
  "toggle_record",
  "toggle_stream",
  "toggle_input_mute",
  "source_visibility",
] as const;

const obsLists = computed(() => {
  const i = obs.value;
  return i?.available && i.status.state === "connected"
    ? { scenes: i.scenes, inputs: i.inputs, sources: i.sources }
    : null;
});

/** Another scene: a source picked from the list that it does not hold is
 *  cleared (a typed one is kept). */
function setObsScene(scene: string | undefined, commit: boolean) {
  if (props.action.type !== "obs") return;
  const lists = obsLists.value;
  const target = props.action.params.target;
  const keep = !lists || !target || (lists.sources[scene ?? ""] ?? []).includes(target);
  params(keep ? { scene } : { scene, target: undefined }, commit);
}

async function browse(directory: boolean) {
  const path = await pickPath({
    title: t(directory ? "actions.form.pickFolderTitle" : "actions.form.pickFileTitle"),
    directory,
    multiple: false,
  });
  if (typeof path === "string") params({ target: path });
}

/** "Application…": the installed applications (#47). */
const pickingApp = ref(false);
function pickApp(app: InstalledApp) {
  pickingApp.value = false;
  params({ target: app.target });
  emit("suggest", { label: app.name, icon: appIcon(app.name) });
}

/** "Parcourir…" in the picker: programs only (Windows: .exe and
 *  shortcuts; Linux: .desktop entries, or any file for a program without
 *  one). */
async function browseApp() {
  pickingApp.value = false;
  const path = await pickPath({
    title: t("actions.form.pickAppTitle"),
    multiple: false,
    defaultPath: isWindows
      ? "C:\\ProgramData\\Microsoft\\Windows\\Start Menu\\Programs"
      : "/usr/share/applications",
    filters: isWindows
      ? [{ name: t("actions.form.appFilter"), extensions: ["exe", "lnk"] }]
      : [
          { name: t("actions.form.appFilterLinux"), extensions: ["desktop"] },
          { name: t("actions.form.allFiles"), extensions: ["*"] },
        ],
  });
  if (typeof path !== "string") return;
  params({ target: path });
  emit("suggest", appSuggestion(path));
}

// Multi action steps.
const steps = computed<MultiStep[]>(() =>
  props.action.type === "multi" ? props.action.params.steps : [],
);
function setSteps(next: MultiStep[], commit = true) {
  change({ type: "multi", params: { steps: next } }, commit);
}
function setStep(index: number, patch: Partial<MultiStep>, commit = true) {
  setSteps(
    steps.value.map((s, i) => (i === index ? { ...s, ...patch } : s)),
    commit,
  );
}
function moveStep(index: number, delta: number) {
  const next = [...steps.value];
  const [step] = next.splice(index, 1);
  next.splice(index + delta, 0, step!);
  setSteps(next);
}
function delay(event: Event): number {
  const value = Math.round(Number((event.target as HTMLInputElement).value));
  return Number.isFinite(value) ? Math.min(Math.max(value, 0), 10000) : 0;
}
</script>

<template>
  <div class="flex flex-col gap-3" :data-testid="testid">
    <label class="flex flex-col gap-1.5 text-xs text-muted">
      {{ t("actions.form.kind") }}
      <select
        class="control"
        :value="action.type"
        data-field="kind"
        @change="setKind(($event.target as HTMLSelectElement).value as ActionKind)"
      >
        <option v-if="action.type === 'unsupported'" value="unsupported" disabled>
          {{ t("actions.kinds.unsupported") }}
        </option>
        <option v-for="k in kinds" :key="k" :value="k">{{ t(`actions.kinds.${k}`) }}</option>
      </select>
    </label>

    <HotkeyEditor
      v-if="action.type === 'hotkey'"
      :keys="action.params.keys"
      @change="(keys) => params({ keys })"
    />

    <label v-else-if="action.type === 'media'" class="flex flex-col gap-1.5 text-xs text-muted">
      {{ t("actions.form.command") }}
      <select
        class="control"
        :value="action.params.command"
        data-field="command"
        @change="params({ command: ($event.target as HTMLSelectElement).value })"
      >
        <option v-for="c in ['play_pause', 'next', 'previous', 'stop']" :key="c" :value="c">
          {{ t(`actions.form.mediaCommands.${c}`) }}
        </option>
      </select>
    </label>

    <template v-else-if="action.type === 'integration'">
      <label class="flex flex-col gap-1.5 text-xs text-muted">
        {{ t("actions.form.integration") }}
        <select
          class="control"
          :value="action.params.integration"
          data-field="integration"
          @change="setIntegration(($event.target as HTMLSelectElement).value)"
        >
          <option v-if="!action.params.integration" value="" disabled>
            {{ t("actions.form.choose") }}
          </option>
          <option v-for="i in integrations" :key="i.id" :value="i.id">
            {{ t(`library.integrations.${i.id}`) }}
          </option>
        </select>
      </label>
      <label v-if="action.params.integration" class="flex flex-col gap-1.5 text-xs text-muted">
        {{ t("actions.form.integrationAction") }}
        <select
          class="control"
          :value="action.params.action"
          data-field="integrationAction"
          @change="
            change({
              type: 'integration',
              params: {
                integration: action.params.integration,
                action: ($event.target as HTMLSelectElement).value,
              },
            })
          "
        >
          <option v-for="a in integrationActions" :key="a" :value="a">
            {{ t(`library.presets.${action.params.integration}.${a}.label`) }}
          </option>
        </select>
      </label>
      <p v-if="action.params.integration" class="text-sm text-muted-2">
        {{ t(`library.integrationHints.${action.params.integration}`) }}
      </p>
    </template>

    <template v-else-if="action.type === 'gamepad'">
      <label class="flex flex-col gap-1.5 text-xs text-muted">
        {{ t("actions.form.padButton") }}
        <select
          class="control"
          :value="action.params.button"
          data-field="button"
          @change="params({ button: ($event.target as HTMLSelectElement).value })"
        >
          <option v-for="b in padButtons" :key="b" :value="b">
            {{ t(`actions.form.padButtons.${b}`) }}
          </option>
        </select>
      </label>
      <p class="text-sm text-muted-2">
        {{ t("actions.form.gamepadHint") }}
      </p>
      <p v-if="gamepadUnavailable" class="text-sm text-cat-orange" data-gamepad-no-driver>
        {{
          t(
            gamepadUnavailable === "restartPending"
              ? "actions.form.gamepadRestart"
              : "actions.form.gamepadNoDriver",
          )
        }}
      </p>
    </template>

    <template v-else-if="action.type === 'volume'">
      <label class="flex flex-col gap-1.5 text-xs text-muted">
        {{ t("actions.form.command") }}
        <select
          class="control"
          :value="action.params.command"
          data-field="command"
          @change="
            params({
              command: ($event.target as HTMLSelectElement).value,
              value: ($event.target as HTMLSelectElement).value === 'set' ? 50 : undefined,
            })
          "
        >
          <option v-for="c in ['up', 'down', 'set', 'toggle_mute']" :key="c" :value="c">
            {{ t(`actions.form.volumeCommands.${c}`) }}
          </option>
        </select>
      </label>
      <label
        v-if="action.params.command !== 'toggle_mute'"
        class="flex flex-col gap-1.5 text-xs text-muted"
      >
        {{ t(action.params.command === "set" ? "actions.form.level" : "actions.form.step") }}
        <input
          class="control"
          type="number"
          data-field="value"
          :min="action.params.command === 'set' ? 0 : 1"
          max="100"
          :value="action.params.value ?? 5"
          @change="
            params({
              value: Math.min(
                100,
                Math.max(
                  action.params.command === 'set' ? 0 : 1,
                  Math.round(Number(($event.target as HTMLInputElement).value)) || 0,
                ),
              ),
            })
          "
        />
      </label>
    </template>

    <label
      v-else-if="action.type === 'microphone'"
      class="flex flex-col gap-1.5 text-xs text-muted"
    >
      {{ t("actions.form.command") }}
      <select
        class="control"
        :value="action.params.command"
        data-field="command"
        @change="params({ command: ($event.target as HTMLSelectElement).value })"
      >
        <option v-for="c in ['toggle_mute', 'mute', 'unmute']" :key="c" :value="c">
          {{ t(`actions.form.micCommands.${c}`) }}
        </option>
      </select>
    </label>

    <template v-else-if="action.type === 'open'">
      <label class="flex flex-col gap-1.5 text-xs text-muted">
        {{ t("actions.form.target") }}
        <DraftInput
          class="control"
          data-field="target"
          :value="action.params.target"
          :maxlength="2048"
          :placeholder="
            t(isWindows ? 'actions.form.targetPlaceholderWin' : 'actions.form.targetPlaceholder')
          "
          @input="(target) => params({ target }, false)"
        />
      </label>
      <p class="text-xs text-muted-2" data-open-hint>{{ t("actions.form.openHint") }}</p>
      <div class="flex flex-wrap gap-2">
        <button type="button" class="small" data-pick-app @click="pickingApp = true">
          <AppWindow :size="14" aria-hidden="true" />{{ t("actions.form.pickApp") }}
        </button>
        <button type="button" class="small" @click="browse(false)">
          <FileText :size="14" aria-hidden="true" />{{ t("actions.form.pickFile") }}
        </button>
        <button type="button" class="small" @click="browse(true)">
          <FolderOpen :size="14" aria-hidden="true" />{{ t("actions.form.pickFolder") }}
        </button>
      </div>
      <label v-if="isWindows" class="flex items-start gap-2 text-sm text-fg">
        <input
          type="checkbox"
          class="mt-0.5 accent-accent"
          data-field="activate"
          :checked="action.params.activate ?? false"
          @change="params({ activate: ($event.target as HTMLInputElement).checked || undefined })"
        />
        <span class="flex flex-col gap-0.5">
          {{ t("actions.form.activate") }}
          <span class="text-xs text-muted-2">{{ t("actions.form.activateHint") }}</span>
        </span>
      </label>
      <AppPicker
        v-if="pickingApp"
        @pick="pickApp"
        @browse="browseApp"
        @close="pickingApp = false"
      />
    </template>

    <HttpForm
      v-else-if="action.type === 'http'"
      :params="action.params"
      @change="(p, commit) => change({ type: 'http', params: p }, commit)"
    />

    <CommandForm
      v-else-if="action.type === 'command'"
      :params="action.params"
      @change="(p, commit) => change({ type: 'command', params: p }, commit)"
    />

    <p
      v-else-if="action.type === 'unsupported'"
      class="text-sm leading-relaxed text-muted-2"
      data-unsupported-hint
    >
      {{
        action.params.kind
          ? t("actions.form.unsupportedHintKind", { kind: action.params.kind })
          : t("actions.form.unsupportedHint")
      }}
    </p>

    <p v-else-if="action.type === 'lock'" class="text-sm text-muted-2">
      {{ t("actions.form.lockHint") }}
    </p>

    <p v-else-if="action.type === 'secondScreen'" class="text-sm text-muted-2">
      {{ t("actions.form.secondScreenHint") }}
      <span
        v-if="secondScreenNote"
        class="mt-1.5 block"
        :class="secondScreenNote.unavailable ? 'text-cat-orange' : ''"
        data-screen-note
      >
        {{ t(`library.${secondScreenNote.key}`, secondScreenNote.params) }}
      </span>
    </p>

    <template v-else-if="action.type === 'navigate'">
      <label class="flex flex-col gap-1.5 text-xs text-muted">
        {{ t("actions.form.command") }}
        <select
          class="control"
          :value="action.params.to"
          data-field="to"
          @change="params({ to: ($event.target as HTMLSelectElement).value, id: undefined })"
        >
          <option
            v-for="to in ['page', 'folder', 'next', 'previous', 'back']"
            :key="to"
            :value="to"
          >
            {{ t(`actions.form.navTo.${to}`) }}
          </option>
        </select>
      </label>
      <label
        v-if="action.params.to === 'page' || action.params.to === 'folder'"
        class="flex flex-col gap-1.5 text-xs text-muted"
      >
        {{ t(action.params.to === "page" ? "actions.form.page" : "actions.form.folder") }}
        <select
          class="control"
          :value="action.params.id ?? ''"
          data-field="id"
          @change="params({ id: ($event.target as HTMLSelectElement).value || undefined })"
        >
          <option value="" disabled>{{ t("actions.form.choose") }}</option>
          <option
            v-for="g in action.params.to === 'page' ? pages : folders"
            :key="g.id"
            :value="g.id"
          >
            {{ g.name }}
          </option>
        </select>
      </label>
    </template>

    <template v-else-if="action.type === 'obs'">
      <label class="flex flex-col gap-1.5 text-xs text-muted">
        {{ t("actions.form.command") }}
        <select
          class="control"
          :value="action.params.command"
          data-field="command"
          @change="
            params({
              command: ($event.target as HTMLSelectElement).value,
              target: undefined,
              scene: undefined,
              mode: undefined,
            })
          "
        >
          <option v-for="c in OBS_COMMANDS" :key="c" :value="c">
            {{ t(`actions.form.obsCommands.${c}`) }}
          </option>
        </select>
      </label>
      <template v-if="action.params.command === 'source_visibility'">
        <ObsNamePicker
          :label="t('actions.form.scene')"
          field="scene"
          :value="action.params.scene"
          :options="obsLists?.scenes ?? null"
          @change="setObsScene"
        />
        <ObsNamePicker
          :label="t('actions.form.source')"
          field="target"
          :value="action.params.target"
          :options="obsLists ? (obsLists.sources[action.params.scene ?? ''] ?? []) : null"
          @change="(target, commit) => params({ target }, commit)"
        />
        <label class="flex flex-col gap-1.5 text-xs text-muted">
          {{ t("actions.form.mode") }}
          <select
            class="control"
            :value="action.params.mode ?? 'toggle'"
            data-field="mode"
            @change="params({ mode: ($event.target as HTMLSelectElement).value })"
          >
            <option v-for="m in ['toggle', 'show', 'hide']" :key="m" :value="m">
              {{ t(`actions.form.obsModes.${m}`) }}
            </option>
          </select>
        </label>
      </template>
      <ObsNamePicker
        v-else-if="
          action.params.command === 'set_scene' || action.params.command === 'toggle_input_mute'
        "
        :label="
          t(action.params.command === 'set_scene' ? 'actions.form.scene' : 'actions.form.input')
        "
        field="target"
        :value="action.params.target"
        :options="
          obsLists
            ? action.params.command === 'set_scene'
              ? obsLists.scenes
              : obsLists.inputs
            : null
        "
        @change="(target, commit) => params({ target }, commit)"
      />
      <p
        v-if="
          !obsLists &&
          action.params.command !== 'toggle_record' &&
          action.params.command !== 'toggle_stream'
        "
        class="text-xs leading-relaxed text-muted"
      >
        {{ t("actions.form.obsOffline") }}
      </p>
      <p
        v-if="action.params.command === 'toggle_input_mute'"
        class="text-xs leading-relaxed text-muted"
        data-input-mute-hint
      >
        {{ t("actions.form.inputMuteHint") }}
      </p>
      <p
        v-if="action.params.command === 'source_visibility'"
        class="text-xs leading-relaxed text-muted"
        data-source-visibility-hint
      >
        {{ t("actions.form.sourceVisibilityHint") }}
      </p>
    </template>

    <div v-else-if="action.type === 'multi'" class="flex flex-col gap-2.5">
      <span class="text-xs font-semibold tracking-[.06em] text-muted uppercase">
        {{ t("actions.form.steps") }}
      </span>
      <p v-if="steps.length === 0" class="text-sm text-muted">{{ t("actions.form.noStep") }}</p>
      <div
        v-for="(step, i) in steps"
        :key="i"
        class="flex flex-col gap-2.5 rounded-xl border border-line-2 bg-bg p-3"
        :data-step="i"
      >
        <div class="flex items-center justify-between">
          <span class="text-sm font-semibold">{{ t("actions.form.stepN", { n: i + 1 }) }}</span>
          <span class="flex gap-1">
            <button
              type="button"
              class="icon"
              :aria-label="t('actions.form.moveUp', { n: i + 1 })"
              :disabled="i === 0"
              @click="moveStep(i, -1)"
            >
              <ChevronUp :size="14" aria-hidden="true" />
            </button>
            <button
              type="button"
              class="icon"
              :aria-label="t('actions.form.moveDown', { n: i + 1 })"
              :disabled="i === steps.length - 1"
              @click="moveStep(i, 1)"
            >
              <ChevronDown :size="14" aria-hidden="true" />
            </button>
            <button
              type="button"
              class="icon"
              :aria-label="t('actions.form.removeStep', { n: i + 1 })"
              @click="setSteps(steps.filter((_, j) => j !== i))"
            >
              <X :size="14" aria-hidden="true" />
            </button>
          </span>
        </div>
        <ActionForm
          :action="step.action"
          @change="(action, commit) => setStep(i, { action }, commit)"
        />
        <label class="flex items-center justify-between gap-2 text-xs text-muted">
          {{ t("actions.form.delay") }}
          <input
            class="control w-24"
            type="number"
            min="0"
            max="10000"
            step="50"
            data-field="delay"
            :value="step.delayMs ?? 0"
            @change="setStep(i, { delayMs: delay($event) })"
          />
        </label>
      </div>
      <button
        type="button"
        class="small self-start"
        :disabled="steps.length >= 20"
        @click="setSteps([...steps, { action: defaultAction('hotkey'), delayMs: 0 }])"
      >
        <Plus :size="14" aria-hidden="true" />{{ t("actions.form.addStep") }}
      </button>
    </div>
  </div>
</template>

<style scoped>
@reference "../../style.css";
.control {
  @apply rounded-[10px] border border-line-2 bg-bg px-3 py-2 text-sm text-fg outline-none focus:border-accent;
}
.small {
  @apply flex items-center gap-1.5 rounded-[10px] border border-line-2 bg-surface-2 px-3 py-1.5 text-sm text-fg hover:bg-surface-active disabled:opacity-40;
}
.icon {
  @apply flex size-7 items-center justify-center rounded-lg border border-line-2 text-muted-2 hover:bg-surface-active disabled:pointer-events-none disabled:opacity-35;
}
</style>
