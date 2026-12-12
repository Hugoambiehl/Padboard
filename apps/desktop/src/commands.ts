// Typed wrappers of the Tauri commands (apps/desktop/src-tauri/src/lib.rs).
import { invoke } from "@tauri-apps/api/core";
import type { ActionOutcome, PairingView } from "./types/status";
import type {
  Edit,
  EditOutcome,
  EditorState,
  GridSize,
  ProfileApp,
  SecondaryGesture,
} from "./generated/types";
import type { UpdatePreferences, UpdatesView } from "./types/updates";
import type { PlatformToolsInfo } from "./types/platformTools";
import type { ScreenSide, VddInfo } from "./types/vdd";
import type { GamepadDriverInfo } from "./types/gamepadDriver";
import type { TrucksView } from "./types/trucks";
import type { DiscordView } from "./types/discord";
import type { F1Settings, F1View } from "./types/f1";

export const startPairing = () => invoke<PairingView>("start_pairing");
export const cancelPairing = () => invoke<void>("cancel_pairing");
export const revokeDevice = (deviceId: string) => invoke<boolean>("revoke_device", { deviceId });
/** Answers the PC's question: may that device start a second screen? */
export const answerScreenRequest = (id: number, allow: boolean) =>
  invoke<boolean>("answer_screen_request", { id, allow });
/** The device must ask again before its next second screen. */
export const forgetScreenDevice = (deviceId: string) =>
  invoke<boolean>("forget_screen_device", { deviceId });
export const setWifiEnabled = (enabled: boolean) => invoke<void>("set_wifi_enabled", { enabled });
export const setAdbPath = (path: string | null) => invoke<void>("set_adb_path", { path });
export const enableKiosk = (serial: string) => invoke<void>("enable_kiosk", { serial });
/** Installs this PC's version on the USB tablet (`adb install -r`); the version installed. */
export const updateUsbTablet = (serial: string) => invoke<string>("update_usb_tablet", { serial });
/** Sends this PC's version to a connected kiosk tablet; progress comes with the status. */
export const updateWifiTablet = (clientId: number) =>
  invoke<string>("update_wifi_tablet", { clientId });
export const exitKiosk = (clientId: number) => invoke<boolean>("exit_kiosk", { clientId });

/** Screensaver of the tablets (`preferences.rs`). */
export interface Screensaver {
  enabled: boolean;
  delaySeconds: number;
}
export const getScreensaver = () => invoke<Screensaver>("get_screensaver");
export const setScreensaver = (screensaver: Screensaver) =>
  invoke<void>("set_screensaver", { screensaver });

// Editor
export const getEditor = () => invoke<EditorState>("get_editor");
/** Rejects with an `EditError` (`{ code, detail }`) when the edit is refused. */
export const applyEdit = (edit: Edit) => invoke<EditOutcome>("edit", { edit });
export const undo = () => invoke<boolean>("undo");
export const redo = () => invoke<boolean>("redo");
export const checkpoint = () => invoke<void>("checkpoint");
export const listKeys = () => invoke<string[]>("list_keys");
/** Keeps a secret header value on the PC (#37); returns its id, never the value again. */
export const storeSecret = (value: string) => invoke<string>("store_secret", { value });
/** How many commands of a button wait for the PC's approval (#37). */
export const pendingCommands = (buttonId: string) =>
  invoke<number>("pending_commands", { buttonId });
/** Approves the commands of a button as they are now in the configuration. */
export const approveCommands = (buttonId: string) =>
  invoke<number>("approve_commands", { buttonId });

/** An installed application (#47): its `open` target and its icon. */
export interface InstalledApp {
  name: string;
  target: string;
  /** A `data:` URL, for the picker only. */
  icon?: string;
}
/** The PC's installed applications, sorted by name. */
export const installedApps = () => invoke<InstalledApp[]>("installed_apps");

/** The running programs, and how the application in front is known (#39). */
export interface RunningPrograms {
  /** `running`: Wayland, a profile follows its program while it runs. */
  tracking: "foreground" | "running" | "none";
  programs: string[];
}
export const runningPrograms = () => invoke<RunningPrograms>("running_programs");
/** The program of an installed application, to link it to a profile. */
export const appProgram = (target: string) => invoke<ProfileApp | null>("app_program", { target });
/** Runs a button's action on this PC; `gesture`: its long press or double tap. */
export const testButton = (buttonId: string, gesture?: SecondaryGesture) =>
  invoke<ActionOutcome>("test_button", { buttonId, gesture: gesture ?? null });

export type ObsStatus =
  | { state: "disabled" }
  | { state: "connecting" }
  | { state: "connected"; version: string }
  | { state: "unreachable"; detail: string }
  | { state: "authFailed" };

/** OBS settings (the password itself never comes back) and state. */
export type ObsInfo =
  | { available: false }
  | {
      available: true;
      enabled: boolean;
      host: string;
      port: number;
      hasPassword: boolean;
      status: ObsStatus;
      scenes: string[];
      inputs: string[];
      /** The sources of each scene, top-down. */
      sources: Record<string, string[]>;
    };

export const getObs = () => invoke<ObsInfo>("get_obs");

// Discord (#92). Errors are plain messages (an invalid id or secret).
export const getDiscord = () => invoke<DiscordView>("get_discord");
export const setDiscord = (clientId: string, secret?: string) =>
  invoke<DiscordView>("set_discord", { clientId, secret: secret ?? null });
export const authorizeDiscord = () => invoke<void>("authorize_discord");
export const forgetDiscord = () => invoke<DiscordView>("forget_discord");

// F1 25 telemetry (#40). Errors are `F1SettingsError` codes.
export const getF1 = () => invoke<F1View>("get_f1");
export const setF1 = (settings: F1Settings) => invoke<F1View>("set_f1", { settings });

// ETS2 / ATS (#93). Errors are `InstallError`s (types/trucks.ts).
/** `fromEvent`: read because of the `trucks` event (logged by the PC). */
export const getTrucks = (fromEvent = false) => invoke<TrucksView>("get_trucks", { fromEvent });
export const installTrucksModule = (folder: string) =>
  invoke<TrucksView>("install_trucks_module", { folder });
export const removeTrucksModule = (folder: string) =>
  invoke<TrucksView>("remove_trucks_module", { folder });
export const addTrucksFolder = (folder: string) =>
  invoke<TrucksView>("add_trucks_folder", { folder });
export const forgetTrucksFolder = (folder: string) =>
  invoke<TrucksView>("forget_trucks_folder", { folder });
/** `password`: undefined keeps the saved one, "" removes it. */
export const setObs = (enabled: boolean, host: string, port: number, password?: string) =>
  invoke<void>("set_obs", { enabled, host, port, password: password ?? null });

// Window and session
/** Hides the window in the tray (and remembers the first-close explanation was seen). */
export const hideToTray = () => invoke<void>("hide_to_tray");
export const quitApp = () => invoke<void>("quit_app");
/** Start with the session (hidden in the tray). */
export const getAutostart = () => invoke<boolean>("get_autostart");
export const setAutostart = (enabled: boolean) => invoke<void>("set_autostart", { enabled });

// Updates
export const getUpdates = () => invoke<UpdatesView>("get_updates");
export const setUpdatePreferences = (preferences: UpdatePreferences) =>
  invoke<void>("set_update_preferences", { preferences });
export const checkForUpdates = () => invoke<void>("check_for_updates");
/** Downloads and checks the update's installer (Windows), then shows it in
 * the Explorer (or starts it, once installers are signed). */
export const installUpdate = () => invoke<void>("install_update");
/** Shows the downloaded installer in the Explorer again. */
export const showUpdateInstaller = () => invoke<void>("show_update_installer");
/** The available version's page (or the releases), in the browser. */
export const openReleasePage = () => invoke<void>("open_release_page");
/** Pages of the user guides (the backend builds the address). */
export type HelpTopic =
  | "antivirus"
  | "usbDriver"
  | "sdkLicense"
  | "platformTools"
  | "vddProject"
  | "vddLicense"
  | "extendedScreen"
  | "vigemProject"
  | "vigemLicense"
  | "gamepadDriver"
  | "discord"
  | "discordPortal"
  | "f1";
export const openHelp = (topic: HelpTopic) => invoke<void>("open_help", { topic });

/** Google's Platform-Tools, downloaded on request (Windows). */
export const platformToolsInfo = () => invoke<PlatformToolsInfo>("platform_tools_info");
/** Rejects with a `PlatformToolsError`. */
export const installPlatformTools = (licenseAccepted: boolean) =>
  invoke<PlatformToolsInfo>("install_platform_tools", { licenseAccepted });
export const removePlatformTools = () => invoke<PlatformToolsInfo>("remove_platform_tools");
/** « Mettre à jour adb »: rejects with a `PlatformToolsError`, the old copy then kept
 * unless it was already removed. */
export const updatePlatformTools = (licenseAccepted: boolean) =>
  invoke<PlatformToolsInfo>("update_platform_tools", { licenseAccepted });

/** Virtual Display Driver, the extended screen (Windows). */
export const vddInfo = () => invoke<VddInfo>("vdd_info");
/** One administrator prompt; rejects with a `VddError`. */
export const installVdd = () => invoke<VddInfo>("install_vdd");
/** One administrator prompt; rejects with a `VddError`. */
export const removeVdd = () => invoke<VddInfo>("remove_vdd");
export const setScreenSide = (side: ScreenSide) => invoke<VddInfo>("set_screen_side", { side });

/** ViGEmBus, the virtual game controller's driver (Windows, #41). */
export const gamepadDriverInfo = () => invoke<GamepadDriverInfo>("gamepad_driver_info");
/** One administrator prompt; rejects with a `GamepadDriverError`. */
export const installGamepadDriver = () => invoke<GamepadDriverInfo>("install_gamepad_driver");
/** One administrator prompt; rejects with a `GamepadDriverError`. */
export const removeGamepadDriver = () => invoke<GamepadDriverInfo>("remove_gamepad_driver");

/** A sensitive action of a pack (`packs::PackSensitive`, by hand). */
export interface PackSensitive {
  kind: "command" | "http" | "open";
  button: string;
  detail: string;
  /** Runs only once approved on the PC. */
  needsApproval: boolean;
}
/** What a pack holds (`packs::PackSummary`, by hand). */
export interface PackSummary {
  name: string;
  description: string | null;
  setup: string | null;
  author: string | null;
  kind: "profile" | "page";
  grid: GridSize;
  pages: number;
  folders: number;
  buttons: number;
  apps: ProfileApp[];
  /** Offer `apps` unticked (a suggestion, like a game). */
  appsOptional: boolean;
  sensitive: PackSensitive[];
  /** HTTP headers whose secret value is to be entered again. */
  emptySecrets: number;
  /** Buttons made by a newer Padboard. */
  unsupported: number;
}
export type PackSource = { from: "file"; path: string } | { from: "builtin"; id: string };
/** The packs shipped with Padboard (#38). */
export const builtinPacks = () => invoke<{ id: string; summary: PackSummary }[]>("builtin_packs");
export const readPack = (source: PackSource) => invoke<PackSummary>("read_pack", { source });
/** Imports a pack; the new profile's or page's id. */
export const importPack = (source: PackSource, keepApps: boolean, profileId: string) =>
  invoke<string>("import_pack", { source, keepApps, profileId });
/** Writes a profile, or one of its pages, as a pack file. */
export const exportPack = (profileId: string, pageId: string | null, path: string) =>
  invoke<void>("export_pack", { profileId, pageId, path });
