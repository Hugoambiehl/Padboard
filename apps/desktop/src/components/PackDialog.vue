<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { useI18n } from "vue-i18n";
import { FileUp, Package, ShieldAlert, X } from "lucide-vue-next";
import { builtinPacks, importPack, readPack, type PackSource, type PackSummary } from "../commands";
import type { ProfileConfig } from "../generated/types";
import { pickFile } from "../editor/fileDialog";

// "Importer un pack" (#38): a pack shipped with Padboard or a file, then
// what it holds (its commands, HTTP addresses and programs listed) before
// anything changes.
const props = defineProps<{ profile: ProfileConfig | null }>();
const emit = defineEmits<{ imported: [id: string, kind: "profile" | "page"]; close: [] }>();
const { t } = useI18n();

const dialog = ref<HTMLDialogElement | null>(null);
const builtins = ref<{ id: string; summary: PackSummary }[]>([]);
const source = ref<PackSource | null>(null);
const summary = ref<PackSummary | null>(null);
const keepApps = ref(true);
const error = ref("");
const busy = ref(false);

onMounted(async () => {
  dialog.value?.showModal();
  builtins.value = await builtinPacks().catch(() => []);
});

function failure(e: unknown): string {
  const code = (e as { code?: string })?.code ?? "unknown";
  return t(`packs.errors.${code}`, t("packs.errors.unknown"));
}

async function choose(next: PackSource) {
  error.value = "";
  try {
    summary.value = await readPack(next);
    source.value = next;
    keepApps.value = !summary.value.appsOptional;
  } catch (e) {
    error.value = failure(e);
  }
}

async function chooseFile() {
  const path = await pickFile({
    title: t("packs.pickFile"),
    filters: [{ name: t("packs.fileFilter"), extensions: ["json"] }],
  });
  if (path) await choose({ from: "file", path });
}

async function confirm() {
  if (!source.value || !summary.value || busy.value) return;
  busy.value = true;
  error.value = "";
  try {
    const id = await importPack(source.value, keepApps.value, props.profile?.id ?? "");
    emit("imported", id, summary.value.kind);
  } catch (e) {
    error.value = failure(e);
  } finally {
    busy.value = false;
  }
}

const approvals = computed(() => summary.value?.sensitive.filter((s) => s.needsApproval) ?? []);
const listed = computed(() => summary.value?.sensitive.filter((s) => !s.needsApproval) ?? []);
</script>

<template>
  <dialog
    ref="dialog"
    class="m-auto flex max-h-[calc(100vh-4rem)] w-[min(38rem,calc(100vw-2rem))] flex-col rounded-2xl border border-line bg-surface p-0 text-fg backdrop:bg-black/60"
    :aria-label="t('packs.title')"
    data-pack-dialog
    @cancel.prevent="emit('close')"
  >
    <header class="flex items-center gap-3 border-b border-line p-5">
      <h2 class="flex-1 font-display text-lg font-semibold">
        {{ summary ? summary.name : t("packs.title") }}
      </h2>
      <button
        type="button"
        class="rounded-lg p-2 text-muted hover:bg-surface-active hover:text-fg"
        :aria-label="t('common.close')"
        @click="emit('close')"
      >
        <X :size="18" aria-hidden="true" />
      </button>
    </header>

    <!-- 1. Which pack. -->
    <div v-if="!summary" class="flex min-h-0 shrink flex-col gap-3 overflow-y-auto p-5">
      <p class="text-sm leading-relaxed text-muted">{{ t("packs.intro") }}</p>
      <button
        v-for="pack in builtins"
        :key="pack.id"
        type="button"
        class="flex items-start gap-3 rounded-[10px] border border-line-2 bg-bg px-3.5 py-3 text-left hover:bg-surface-active"
        :data-builtin-pack="pack.id"
        @click="choose({ from: 'builtin', id: pack.id })"
      >
        <Package :size="18" class="mt-0.5 shrink-0 text-accent" aria-hidden="true" />
        <span class="flex min-w-0 flex-col gap-0.5">
          <span class="text-sm font-medium">{{ pack.summary.name }}</span>
          <span class="text-xs leading-relaxed text-muted">{{ pack.summary.description }}</span>
        </span>
      </button>
      <button type="button" class="small self-start" data-pack-file @click="chooseFile">
        <FileUp :size="14" aria-hidden="true" />{{ t("packs.fromFile") }}
      </button>
    </div>

    <!-- 2. What it holds. -->
    <div v-else class="flex min-h-0 shrink flex-col gap-4 overflow-y-auto p-5" data-pack-summary>
      <p v-if="summary.description" class="text-sm leading-relaxed text-muted">
        {{ summary.description }}
      </p>
      <p class="text-sm">
        {{
          summary.kind === "profile"
            ? t("packs.contentProfile", {
                pages: summary.pages,
                folders: summary.folders,
                buttons: summary.buttons,
              })
            : t("packs.contentPage", {
                profile: profile?.name ?? "",
                folders: summary.folders,
                buttons: summary.buttons,
              })
        }}
        <span v-if="summary.author" class="text-muted"
          >· {{ t("packs.author", { author: summary.author }) }}</span
        >
      </p>
      <p
        v-if="
          summary.kind === 'page' &&
          profile &&
          (summary.grid.cols > profile.grid.cols || summary.grid.rows > profile.grid.rows)
        "
        class="text-xs text-muted-2"
      >
        {{ t("packs.gridGrows", { cols: summary.grid.cols, rows: summary.grid.rows }) }}
      </p>

      <section
        v-if="summary.setup"
        class="flex flex-col gap-1.5 rounded-[10px] border border-line-2 bg-bg p-3"
      >
        <h3 class="text-xs font-semibold tracking-wide text-muted uppercase">
          {{ t("packs.setup") }}
        </h3>
        <p class="text-sm leading-relaxed whitespace-pre-line" data-pack-setup>
          {{ summary.setup }}
        </p>
      </section>

      <label v-if="summary.apps.length" class="flex items-start gap-2 text-sm" data-pack-apps>
        <input v-model="keepApps" type="checkbox" class="mt-0.5 accent-accent" />
        <span class="flex flex-col gap-0.5">
          {{ t("packs.keepApps") }}
          <span class="font-mono text-xs text-muted-2">
            {{ summary.apps.map((a) => a.program || a.aumid).join(", ") }}
          </span>
        </span>
      </label>

      <section
        v-if="approvals.length"
        class="flex flex-col gap-2 rounded-[10px] border border-cat-orange/35 bg-cat-orange/10 p-3"
        data-pack-approvals
      >
        <h3 class="flex items-center gap-1.5 text-sm font-semibold text-[#FFC59A]">
          <ShieldAlert :size="15" aria-hidden="true" />{{ t("packs.approvalsTitle") }}
        </h3>
        <p class="text-xs leading-relaxed text-[#FFD9BD]">{{ t("packs.approvalsHint") }}</p>
        <ul class="flex flex-col gap-1">
          <li v-for="(item, i) in approvals" :key="i" class="text-xs">
            <span class="text-muted">{{ item.button }} ·</span>
            {{ t(`packs.kinds.${item.kind}`) }}
            <code class="font-mono break-all">{{ item.detail }}</code>
          </li>
        </ul>
      </section>
      <section v-if="listed.length" class="flex flex-col gap-2" data-pack-listed>
        <h3 class="text-xs font-semibold tracking-wide text-muted uppercase">
          {{ t("packs.listedTitle") }}
        </h3>
        <ul class="flex flex-col gap-1">
          <li v-for="(item, i) in listed" :key="i" class="text-xs">
            <span class="text-muted">{{ item.button }} ·</span>
            {{ t(`packs.kinds.${item.kind}`) }}
            <code class="font-mono break-all">{{ item.detail }}</code>
          </li>
        </ul>
      </section>
      <p v-if="summary.emptySecrets" class="text-xs text-muted-2">
        {{ t("packs.emptySecrets", summary.emptySecrets) }}
      </p>
      <p v-if="summary.unsupported" class="text-xs text-muted-2">
        {{ t("packs.unsupported", summary.unsupported) }}
      </p>
    </div>

    <p v-if="error" class="px-5 pb-3 text-sm text-[#FF8A8A]" role="alert" data-pack-error>
      {{ error }}
    </p>
    <footer v-if="summary" class="flex justify-end gap-2 border-t border-line px-5 py-3">
      <button
        type="button"
        class="small"
        @click="
          summary = null;
          source = null;
        "
      >
        {{ t("packs.back") }}
      </button>
      <button
        type="button"
        class="rounded-[10px] bg-accent px-4 py-1.5 text-sm font-medium text-white hover:opacity-90 disabled:opacity-50"
        :disabled="busy || (summary.kind === 'page' && !profile)"
        data-pack-import
        @click="confirm"
      >
        {{
          summary.kind === "profile"
            ? t("packs.importProfile")
            : t("packs.importPage", { profile: profile?.name ?? "" })
        }}
      </button>
    </footer>
  </dialog>
</template>

<style scoped>
@reference "../style.css";
.small {
  @apply flex items-center gap-1.5 rounded-[10px] border border-line-2 bg-surface-2 px-3 py-1.5 text-sm text-fg hover:bg-surface-active disabled:pointer-events-none disabled:opacity-40;
}
</style>
