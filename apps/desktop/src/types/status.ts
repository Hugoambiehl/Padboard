// Hand-written mirror of apps/desktop/src-tauri/src/state.rs (UI state, not the
// tablet protocol). Keep both in sync.

import type { UpdateOutcome } from "../generated/types";

export type ListenerState = "off" | "starting" | "listening" | "error";
export type Transport = "usb" | "wifi";

export interface InvalidSetting {
  variable: string;
  value: string;
}

export interface ListenerStatus {
  state: ListenerState;
  port: number;
  address: string;
  errorDetail: string | null;
}

export type MdnsStatus =
  { state: "off" } | { state: "announced" } | { state: "error"; detail: string };

export interface LanAddress {
  address: string;
  interface: string;
  /** Wi-Fi or Ethernet: where tablets can reach the PC. */
  physical: boolean;
}

export interface WifiStatus {
  enabled: boolean;
  /** Set when PADBOARD_BIND or the test mode forces Wi-Fi on (true) or off (false). */
  forced: boolean | null;
  /** The test mode forces it (off), not PADBOARD_BIND. */
  forcedByTestMode: boolean;
  listener: ListenerStatus;
  lanAddresses: LanAddress[];
  fingerprint: string | null;
  tlsError: string | null;
  mdns: MdnsStatus;
}

export interface ServerStatus {
  name: string;
  usb: ListenerStatus;
  wifi: WifiStatus;
  invalidSettings: InvalidSetting[];
  /** This PC's version: tablets with an older app are offered it. */
  appVersion: string;
  /** Its tablet versionCode (null for a development version). */
  appVersionCode: number | null;
  /** A development version (X.Y.Z-dev): no published APK. */
  development: boolean;
  /** For a development version, the versionCode of its own tablet builds. */
  developmentCode: number | null;
}

export interface ClientInfo {
  id: number;
  deviceId: string;
  deviceName: string;
  transport: Transport;
  peer: string;
  connectedAtMs: number;
  /** The tablet is in kiosk mode. */
  kiosk: boolean;
  /** Its app's version and protocol, from `hello`. */
  tablet: TabletInfo;
  /** An update sent over this connection. */
  update: TabletUpdate | null;
}

/** Mirror of `server::TabletInfo`. */
export interface TabletInfo {
  protocolVersion: number;
  /** The protocols differ: the session only serves updates. */
  updateOnly: boolean;
  appVersion: string | null;
  appVersionCode: number | null;
  /** Installs updates without asking (kiosk mode). */
  silentInstall: boolean;
}

/** Mirror of `tablet_update::TabletUpdate`. */
export type TabletUpdate =
  | { state: "sending"; version: string; sent: number; total: number }
  | { state: "installing"; version: string }
  | { state: "failed"; version: string; outcome: UpdateOutcome };

/** A tablet whose Wi-Fi session went silent (the network may keep them apart). */
export interface DroppedTablet {
  deviceId: string;
  deviceName: string;
  atMs: number;
}

/** Mirror of `usb_peer::UsbRefusal`: a connection refused on the USB port. */
export interface UsbRefusal {
  atMs: number;
  pid: number | null;
  program: string | null;
  /** Absent: another process than the adb server; else why it could not be told. */
  unverifiable: "noAdbServer" | "peerNotFound" | "ownersUnknown" | "tableUnreadable" | null;
}

/** A paired tablet turned away: its app is too old for Wi-Fi updates. */
export interface OutdatedTablet {
  deviceId: string;
  deviceName: string;
  transport: Transport;
  atMs: number;
}

export type PairingView =
  | { state: "idle" }
  | { state: "active"; pin: string; expiresAtMs: number; attemptsLeft: number }
  | { state: "expired" }
  | { state: "locked" }
  | { state: "paired"; deviceName: string };

export interface PairedDevice {
  deviceId: string;
  name: string;
  pairedAtMs: number;
  lastSeenMs: number | null;
}

export type AdbState =
  | { state: "searching" }
  | { state: "missing"; chosen: string | null }
  | { state: "ready"; path: string; version: string | null }
  | { state: "error"; path: string; detail: string }
  /** The running server is another adb's version (`client` vs `server`, e.g. 41): left alone. */
  | { state: "conflict"; path: string; client: number; server: number };

export type DeviceState =
  | { state: "unauthorized" }
  | { state: "noPermission" }
  | { state: "offline" }
  | { state: "checking" }
  | { state: "noPadboard" }
  | { state: "ready" }
  | { state: "failed"; detail: string }
  | { state: "other"; adbState: string };

/** Device owner read with `dpm list-owners` (adb.rs `KioskState`). */
export type KioskState =
  | { state: "unknown" }
  | { state: "off" }
  | { state: "on" }
  | { state: "otherOwner"; owner: string };

/** Why kiosk mode was refused (adb.rs `KioskError`). */
export type KioskError =
  | { code: "testMode" | "noAdb" | "busy" | "accounts" | "users" }
  | { code: "otherOwner"; owner: string }
  | { code: "failed"; detail: string };

/** Why a USB tablet could not be updated (adb.rs `UsbUpdateError`). */
export type UsbUpdateError =
  | {
      code:
        "testMode" | "noAdb" | "busy" | "noPadboard" | "notNewer" | "signatureMismatch" | "storage";
    }
  | { code: "apk"; error: ApkError }
  | { code: "failed"; detail: string };

/** Why an update could not be sent over Wi-Fi (tablet_update.rs `WifiUpdateError`). */
export type WifiUpdateError =
  | { code: "apk"; error: ApkError }
  | { code: "offer"; reason: "gone" | "notSilent" | "notNewer" }
  | { code: "tooLarge" };

/** Why the tablet APK is not available (updates/tablet.rs `ApkError`). */
export type ApkError =
  | { code: "noKey" }
  | { code: "notPublished"; version: string }
  | { code: "network" | "signature" | "storage"; detail: string };

/** An installed app's version (adb.rs `AppVersion`). */
export interface AppVersion {
  name: string | null;
  code: number;
}

export interface UsbDevice {
  serial: string;
  model: string | null;
  state: DeviceState;
  /** The installed Padboard's version. */
  app: AppVersion | null;
  kiosk: KioskState;
}

export interface UsbStatus {
  adb: AdbState;
  devices: UsbDevice[];
  /** The adb server stopped 3 times within a minute: another program stops it. */
  serverUnstable: boolean;
  /** adb's location was chosen in the settings: the automatic search can be restored. */
  adbChosen: boolean;
}

export type ActionErrorCode =
  | "invalid"
  | "unsupported"
  | "unavailable"
  | "failed"
  | "newerVersion"
  | "notApproved"
  | "httpStatus"
  /** Windows: ViGEmBus is not installed (#41). */
  | "gamepadNoDriver"
  /** Windows: ViGEmBus was removed, the PC must restart first. */
  | "gamepadRestart";

export type ActionOutcome =
  | { status: "ok" }
  | {
      status: "error";
      code: ActionErrorCode;
      detail: string;
      /** The status an HTTP request answered ("404 Not Found"), never the address. */
      httpStatus?: string;
    };

export interface ActivityEntry {
  id: number;
  atMs: number;
  deviceName: string | null;
  buttonId: string;
  label: string | null;
  /** Which of the button's actions ran (`gestures::Gesture`). */
  gesture: "tap" | "longPress" | "doubleTap" | "hold";
  outcome: ActionOutcome;
}

export interface Snapshot {
  server: ServerStatus;
  clients: ClientInfo[];
  pairing: PairingView;
  pairedDevices: PairedDevice[];
  usb: UsbStatus;
  outdatedTablets: OutdatedTablet[];
  /** Paired tablets whose Wi-Fi session went silent and was dropped. */
  droppedWifi: DroppedTablet[];
  /** The last connection refused on the USB port. */
  usbRefused: UsbRefusal | null;
  /** The tablet showing the second screen (shown with "Arrêter"). */
  secondScreen: { clientId: number; deviceName: string } | null;
  /** The PC's user is asked whether a device may start a second screen. */
  screenRequest: ScreenRequest | null;
  /** Devices allowed to start a second screen without asking. */
  screenDevices: ScreenDevice[];
  /** A profile shown because its application is in front (#39). */
  autoProfile: AutoProfile | null;
  activity: ActivityEntry[];
}

/** `AutoProfileView` (#39). */
export interface AutoProfile {
  profileId: string;
  profileName: string;
  /** The application's name, as linked in the profile. */
  appName: string;
}

/** A question about a second screen (`ScreenRequestView`). */
export interface ScreenRequest {
  id: number;
  deviceName: string;
  transport: "usb" | "wifi";
  /** The answer will be remembered (verified connection). */
  remembered: boolean;
}

/** A device allowed to start a second screen without asking (`ScreenDevice`). */
export interface ScreenDevice {
  deviceId: string;
  name: string;
  allowedAtMs: number;
}
