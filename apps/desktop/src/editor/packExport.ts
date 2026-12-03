// Export of a profile or a page as a pack file (#38): the PC writes it,
// without secrets; a failure shows in the editor's error toast.
import { pickSavePath } from "./fileDialog";
import { exportPack } from "../commands";
import { useEditor } from "../composables/useEditor";
import { i18n } from "../i18n";

/** `ETS2 / Cabine` → `ETS2 - Cabine.padboard.json`. */
export function packFileName(name: string): string {
  const safe = name.replace(/[\\/:*?"<>|]+/g, "-").trim() || "pack";
  return `${safe}.padboard.json`;
}

/** Asks where to write the pack, then writes it. */
export async function exportPackTo(profileId: string, pageId: string | null, name: string) {
  const { t } = i18n.global;
  const path = await pickSavePath({
    title: t("packs.exportTitle"),
    defaultPath: packFileName(name),
    filters: [{ name: t("packs.fileFilter"), extensions: ["json"] }],
  });
  if (typeof path !== "string") return;
  try {
    await exportPack(profileId, pageId, path);
  } catch (e) {
    useEditor().lastError.value = { code: "packExport", detail: String(e) };
  }
}
