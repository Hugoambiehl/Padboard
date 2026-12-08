import {
  open,
  save,
  type OpenDialogOptions,
  type SaveDialogOptions,
} from "@tauri-apps/plugin-dialog";

// The native file dialogs. End-to-end tests cannot drive them (and Tauri's
// `invoke` cannot be replaced from the page): they set
// `window.__padboardE2eDialog` to the path the next dialog answers.
declare global {
  interface Window {
    __padboardE2eDialog?: string;
  }
}

function testAnswer(): string | undefined {
  const path = window.__padboardE2eDialog;
  delete window.__padboardE2eDialog;
  return path;
}

/** One file to open, or `null` when cancelled. */
export async function pickFile(options: OpenDialogOptions): Promise<string | null> {
  const answer = testAnswer();
  if (answer !== undefined) return answer;
  const path = await open({ ...options, multiple: false, directory: false });
  return typeof path === "string" ? path : null;
}

/** One folder, or `null` when cancelled. */
export async function pickFolder(options: OpenDialogOptions): Promise<string | null> {
  const answer = testAnswer();
  if (answer !== undefined) return answer;
  const path = await open({ ...options, multiple: false, directory: true });
  return typeof path === "string" ? path : null;
}

/** Where to save, or `null` when cancelled. */
export async function pickSavePath(options: SaveDialogOptions): Promise<string | null> {
  return testAnswer() ?? (await save(options));
}
