<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { outcomeError } from "../../editor/outcomeText";
import { Play, Plus, X } from "lucide-vue-next";
import ActionForm from "./ActionForm.vue";
import { useEditor } from "../../composables/useEditor";
import { testButton } from "../../commands";
import { isSystemAction } from "../../editor/actionText";
import { defaultAction } from "../../editor/actionDefaults";
import { integrationPreset } from "../../editor/integrations";
import { useLibrary } from "../../composables/useLibrary";
import { SecondaryGesture, type Action, type ButtonConfig } from "../../generated/types";

// How a button reacts besides a tap (#36): a hotkey held while the finger
// is down, or a second action on a long press and on a double tap. Hold
// mode and second actions exclude each other (the PC checks it too).
const props = defineProps<{ button: ButtonConfig }>();
const emit = defineEmits<{
  /** The button's own action, changed by the hold toggle. */
  action: [action: Action, commit: boolean];
}>();
const { t } = useI18n();
const { edit, checkpoint } = useEditor();

const { presets } = useLibrary();
/** A hotkey, a game controller button (#41), or an integration action
 *  that says it can be held (#40). */
const holdable = computed(() => {
  const action = props.button.action;
  if (action.type === "hotkey" || action.type === "gamepad") return action;
  if (action.type === "integration" && integrationPreset(presets.value, action)?.holdable) {
    return action;
  }
  return null;
});
const held = computed(() => !!holdable.value?.params.hold);
const hasSecond = computed(() => !!props.button.longPress || !!props.button.doubleTap);

function setHold(on: boolean) {
  const action = holdable.value;
  if (!action) return;
  // `hold` is left out when off (never `false` in the file).
  const hold = on || undefined;
  emit("action", { ...action, params: { ...action.params, hold } } as Action, true);
}

const gestures = [
  { gesture: SecondaryGesture.LongPress, key: "longPress", field: "longPress" },
  { gesture: SecondaryGesture.DoubleTap, key: "doubleTap", field: "doubleTap" },
] as const;

async function setSecond(gesture: SecondaryGesture, action: Action | undefined, commit = true) {
  await edit({
    type: "setGestureAction",
    params: { buttonId: props.button.id, gesture, action },
  });
  if (commit) await checkpoint();
}

// "Tester": runs that action on this PC, as for the button's own.
const tests = ref<Record<string, "idle" | "running" | "ok" | "error">>({});
const testErrors = ref<Record<string, string>>({});
watch(
  () => props.button.id,
  () => (tests.value = {}),
);
async function runTest(gesture: SecondaryGesture) {
  tests.value[gesture] = "running";
  try {
    const outcome = await testButton(props.button.id, gesture);
    if (outcome.status === "ok") {
      tests.value[gesture] = "ok";
    } else {
      tests.value[gesture] = "error";
      testErrors.value[gesture] = outcomeError(t, outcome);
    }
  } catch (e) {
    tests.value[gesture] = "error";
    testErrors.value[gesture] = String(e);
  }
  setTimeout(() => (tests.value[gesture] = "idle"), 2000);
}
function testable(action: Action) {
  return isSystemAction(action) && !(action.type === "hotkey" && action.params.keys.length === 0);
}
</script>

<template>
  <div
    class="flex flex-col gap-3 rounded-[14px] border border-line-2 bg-surface-2 p-4"
    data-gestures
  >
    <span class="text-xs font-semibold tracking-[.06em] text-muted uppercase">
      {{ t("gestures.title") }}
    </span>

    <label
      v-if="holdable"
      class="flex items-start gap-2.5 text-sm"
      :class="hasSecond && 'opacity-50'"
    >
      <input
        type="checkbox"
        class="mt-0.5 accent-accent"
        data-field="hold"
        :checked="held"
        :disabled="hasSecond"
        @change="setHold(($event.target as HTMLInputElement).checked)"
      />
      <span class="flex flex-col gap-1">
        {{ t(holdable?.type === "hotkey" ? "gestures.hold" : "gestures.holdPad") }}
        <span class="text-xs leading-relaxed text-muted">
          {{
            hasSecond
              ? t("gestures.holdExcluded")
              : t(holdable?.type === "hotkey" ? "gestures.holdHint" : "gestures.holdPadHint")
          }}
        </span>
      </span>
    </label>

    <template v-for="g in gestures" :key="g.gesture">
      <div
        v-if="button[g.field]"
        class="flex flex-col gap-2.5 border-t border-line-2 pt-3"
        :data-gesture="g.gesture"
      >
        <div class="flex items-center justify-between gap-2">
          <span class="text-sm font-semibold">{{ t(`gestures.${g.key}`) }}</span>
          <button
            type="button"
            class="rounded-md p-1 text-muted hover:bg-surface-active hover:text-fg"
            :aria-label="t('gestures.remove', { gesture: t(`gestures.${g.key}`) })"
            :title="t('gestures.remove', { gesture: t(`gestures.${g.key}`) })"
            data-remove
            @click="setSecond(g.gesture, undefined)"
          >
            <X :size="15" aria-hidden="true" />
          </button>
        </div>
        <ActionForm
          :key="`${button.id}-${g.gesture}`"
          :action="button[g.field]!"
          allow-multi
          secondary
          :testid="`gesture-${g.gesture}`"
          @change="(action, commit) => setSecond(g.gesture, action, commit)"
        />
        <p
          v-if="g.gesture === SecondaryGesture.DoubleTap"
          class="text-xs leading-relaxed text-muted"
        >
          {{ t("gestures.doubleTapWait") }}
        </p>
        <button
          type="button"
          class="flex items-center justify-center gap-2 rounded-[10px] border border-line-2 px-3 py-2 text-sm transition-colors hover:bg-surface-active disabled:pointer-events-none disabled:opacity-40"
          :class="tests[g.gesture] === 'error' && 'text-[#FFC2C2]'"
          :disabled="tests[g.gesture] === 'running' || !testable(button[g.field]!)"
          data-test
          @click="runTest(g.gesture)"
        >
          <Play :size="14" aria-hidden="true" />
          {{
            tests[g.gesture] === "ok"
              ? t("inspector.tested")
              : tests[g.gesture] === "error"
                ? testErrors[g.gesture]
                : t("inspector.test")
          }}
        </button>
      </div>
      <button
        v-else
        type="button"
        class="flex items-center gap-2 rounded-[10px] border border-dashed border-line-2 px-3 py-2 text-sm text-muted-2 transition-colors hover:bg-surface-active disabled:pointer-events-none disabled:opacity-40"
        :disabled="held"
        :title="held ? t('gestures.secondExcluded') : undefined"
        :data-add="g.gesture"
        @click="setSecond(g.gesture, defaultAction('hotkey'))"
      >
        <Plus :size="15" aria-hidden="true" />
        {{ t(`gestures.add.${g.key}`) }}
      </button>
    </template>
    <p v-if="held" class="text-xs leading-relaxed text-muted">{{ t("gestures.secondExcluded") }}</p>
  </div>
</template>
