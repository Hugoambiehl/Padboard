<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { useI18n } from "vue-i18n";
import { CircleQuestionMark, Monitor } from "lucide-vue-next";
import BaseCard from "./BaseCard.vue";
import VddDialog from "./VddDialog.vue";
import { openHelp, removeVdd, setScreenSide, vddInfo } from "../commands";
import type { ScreenSide, VddInfo } from "../types/vdd";
import { asVddError, vddErrorText } from "../vdd";

/**
 * The extended screen (Windows): Virtual Display Driver installed on
 * request, its side, its removal (docs/design/second-screen.md, section 7,
 * step 6). Shown only where it is offered.
 */
defineProps<{ shownOn: string | null }>();
const { t } = useI18n();
const info = ref<VddInfo | null>(null);
const installing = ref(false);
const removing = ref(false);
const error = ref<string | null>(null);
/** « L'écran virtuel a été retiré. » after a removal. */
const removed = ref(false);

onMounted(async () => {
  try {
    info.value = await vddInfo();
  } catch {
    info.value = null;
  }
});

async function remove() {
  if (removing.value || !info.value) return;
  removing.value = true;
  error.value = null;
  removed.value = false;
  try {
    info.value = await removeVdd();
    removed.value = true;
  } catch (e) {
    const failure = asVddError(e);
    error.value =
      failure.code === "refused"
        ? t("extendedScreen.error.removeRefused")
        : vddErrorText(t, failure, info.value.version);
  } finally {
    removing.value = false;
  }
}

async function choose(side: ScreenSide) {
  error.value = null;
  removed.value = false;
  try {
    info.value = await setScreenSide(side);
  } catch (e) {
    error.value = String(e);
  }
}

function installed(next: VddInfo) {
  info.value = next;
  removed.value = false;
  installing.value = false;
}

const sides: ScreenSide[] = ["left", "right"];

/**
 * The rescue text: Windows offers « Déconnecter cet écran » only with two
 * physical monitors or more (Windows test plan 28.4).
 */
const rescue = computed(() => {
  const count = info.value?.physicalMonitors;
  if (count == null) return t("extendedScreen.rescue");
  return count <= 1 ? t("extendedScreen.rescueOne") : t("extendedScreen.rescueSeveral");
});
</script>

<template>
  <BaseCard
    v-if="info?.offered"
    :title="t('extendedScreen.title')"
    :icon="Monitor"
    data-extended-screen
  >
    <p class="text-sm text-muted-2">
      <template v-if="!info.installed">{{ t("extendedScreen.notInstalled") }}</template>
      <template v-else-if="info.byPadboard">{{ t("extendedScreen.installed") }}</template>
      <template v-else>{{ t("extendedScreen.installedElsewhere") }}</template>
    </p>
    <p v-if="info.installed && shownOn" class="text-sm text-fg" data-extended-shown>
      {{ t("extendedScreen.shown", { name: shownOn }) }}
    </p>
    <template v-if="!info.installed">
      <p class="text-xs text-muted">{{ t("extendedScreen.intro") }}</p>
      <button
        type="button"
        class="self-start rounded-[10px] bg-accent px-3.5 py-2 text-sm font-medium text-bg transition-opacity hover:opacity-90"
        data-vdd-open
        @click="installing = true"
      >
        {{ t("extendedScreen.install") }}
      </button>
    </template>
    <template v-else>
      <div class="flex items-center gap-3">
        <span class="text-sm">{{ t("extendedScreen.side") }}</span>
        <div class="flex rounded-[10px] border border-line-2 bg-surface-2 p-0.5" role="group">
          <button
            v-for="side in sides"
            :key="side"
            type="button"
            class="rounded-lg px-3 py-1.5 text-sm transition-colors"
            :class="info.side === side ? 'bg-surface-active text-fg' : 'text-muted-2 hover:text-fg'"
            :aria-pressed="info.side === side"
            :data-screen-side="side"
            @click="choose(side)"
          >
            {{ t(`extendedScreen.${side}`) }}
          </button>
        </div>
      </div>
      <p class="text-xs text-muted">{{ t("extendedScreen.sideHint") }}</p>
      <p class="text-xs text-muted-2" data-vdd-rescue>{{ rescue }}</p>
      <div class="flex flex-wrap items-center gap-2">
        <button
          type="button"
          class="rounded-lg border border-line-2 bg-surface px-2.5 py-1.5 text-xs text-muted-2 transition-colors hover:bg-surface-active hover:text-fg disabled:opacity-50"
          :disabled="removing"
          :aria-busy="removing"
          data-vdd-remove
          @click="remove"
        >
          {{ removing ? t("extendedScreen.removing") : t("extendedScreen.remove") }}
        </button>
        <button
          type="button"
          class="flex items-center gap-1.5 text-xs text-accent hover:underline"
          @click="openHelp('extendedScreen')"
        >
          <CircleQuestionMark :size="13" aria-hidden="true" />
          {{ t("extendedScreen.help") }}
        </button>
      </div>
      <p class="text-xs text-muted">{{ t("extendedScreen.removeHint") }}</p>
    </template>
    <p v-if="removed && !info.installed" class="text-sm text-cat-teal" data-vdd-removed>
      {{ t("extendedScreen.removed") }}
    </p>
    <p v-if="error" class="text-sm text-cat-red" data-vdd-card-error>{{ error }}</p>
    <VddDialog
      v-if="installing"
      :version="info.version"
      @close="installing = false"
      @installed="installed"
    />
  </BaseCard>
</template>
