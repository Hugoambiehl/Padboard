<script setup lang="ts">
import { computed } from "vue";
import { Hand, Timer } from "lucide-vue-next";
import { useI18n } from "vue-i18n";
import IconPaths from "./IconPaths.vue";
import { categoryColors } from "../../editor/colors";
import type { ButtonConfig } from "../../generated/types";

/** Icon tile and label of a button, as on the tablet (the label's initial without icon). */
const props = defineProps<{ button: ButtonConfig; compact?: boolean }>();
const colors = computed(() => categoryColors[props.button.color]);
const initial = computed(() => props.button.label.trim().charAt(0).toUpperCase());
const { t } = useI18n();
/** Hold mode, long press, double tap (#36): small marks after the label. */
const held = computed(() => {
  const action = props.button.action;
  return (
    (action.type === "hotkey" || action.type === "gamepad" || action.type === "integration") &&
    !!action.params.hold
  );
});
</script>

<template>
  <span
    class="flex size-8 shrink-0 items-center justify-center rounded-[9px] font-display text-base font-semibold"
    :style="{ background: colors.bg, color: colors.fg }"
  >
    <IconPaths v-if="button.icon" :paths="button.icon.paths" :size="17" :color="colors.fg" />
    <template v-else>{{ initial }}</template>
  </span>
  <span class="flex w-full min-w-0 flex-col">
    <span class="flex min-w-0 items-center gap-1">
      <span class="truncate text-xs font-semibold">{{ button.label }}</span>
      <Hand
        v-if="held"
        :size="11"
        class="shrink-0 text-muted"
        :aria-label="t('gestures.hold')"
        data-mark="hold"
      />
      <Timer
        v-if="button.longPress"
        :size="11"
        class="shrink-0 text-muted"
        :aria-label="t('gestures.longPress')"
        data-mark="longPress"
      />
      <span
        v-if="button.doubleTap"
        class="shrink-0 text-[10px] leading-none font-semibold text-muted"
        :aria-label="t('gestures.doubleTap')"
        data-mark="doubleTap"
        >2×</span
      >
    </span>
    <span v-if="!compact && button.subtitle" class="truncate text-[11px] text-muted">
      {{ button.subtitle }}
    </span>
  </span>
</template>
