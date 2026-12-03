<script setup lang="ts">
import { useI18n } from "vue-i18n";
import DraftInput from "./DraftInput.vue";

// An OBS name (scene, input, source): picked from OBS's list while it is
// connected (`options`), typed otherwise. A name no longer in the list
// stays shown, marked as missing.
const props = defineProps<{
  label: string;
  field: string;
  value: string | undefined;
  options: string[] | null;
}>();
const emit = defineEmits<{
  /** `commit`: a choice in the list (ends the undo entry), not typing. */
  change: [value: string | undefined, commit: boolean];
}>();
const { t } = useI18n();
</script>

<template>
  <label class="flex flex-col gap-1.5 text-xs text-muted">
    {{ label }}
    <select
      v-if="props.options"
      class="control"
      :value="props.value ?? ''"
      :data-field="field"
      @change="emit('change', ($event.target as HTMLSelectElement).value || undefined, true)"
    >
      <option value="" disabled>{{ t("actions.form.choose") }}</option>
      <option v-for="name in props.options" :key="name" :value="name">
        {{ name }}
      </option>
      <option v-if="props.value && !props.options.includes(props.value)" :value="props.value">
        {{ t("actions.form.missing", { name: props.value }) }}
      </option>
    </select>
    <DraftInput
      v-else
      class="control"
      :data-field="field"
      :value="props.value ?? ''"
      :maxlength="256"
      @input="(text) => emit('change', text || undefined, false)"
    />
  </label>
</template>

<style scoped>
@reference "../../style.css";
/* Same as ActionForm's fields (scoped styles do not reach this component). */
.control {
  @apply rounded-[10px] border border-line-2 bg-bg px-3 py-2 text-sm text-fg outline-none focus:border-accent;
}
</style>
