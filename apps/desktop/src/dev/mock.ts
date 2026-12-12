// Development-only preview without the Rust backend: `npm run dev`, then open
// http://localhost:1420/?mock in a browser (or a headless one for
// screenshots). Never loaded by the Tauri app or the production build.
import { mockIPC } from "@tauri-apps/api/mocks";
import type { EditorState } from "../generated/types";
import type { Snapshot } from "../types/status";
import fixture from "./fixture-config.json";

const params = new URLSearchParams(location.search);

const editor: EditorState = {
  config: fixture as EditorState["config"],
  canUndo: true,
  canRedo: false,
};

const status: Snapshot = {
  server: {
    name: "PC-HUGO",
    usb: { state: "listening", port: 47321, address: "127.0.0.1:47321", errorDetail: null },
    wifi: {
      enabled: true,
      forced: null,
      forcedByTestMode: false,
      listener: { state: "listening", port: 47322, address: "0.0.0.0:47322", errorDetail: null },
      lanAddresses: [
        { address: "192.168.1.42", interface: "wlan0", physical: true },
        { address: "172.18.0.1", interface: "br-568a00b37a31", physical: false },
      ],
      fingerprint: "44QK-JFGX-DRZ6",
      tlsError: null,
      mdns: { state: "announced" },
    },
    invalidSettings: [],
    // `&dev=1`: a development build (no published APK).
    ...(new URLSearchParams(location.search).get("dev") === "1"
      ? { appVersion: "0.2.0-dev", appVersionCode: null, development: true, developmentCode: 20000 }
      : { appVersion: "0.2.0", appVersionCode: 20099, development: false, developmentCode: null }),
  },
  clients: [
    {
      id: 1,
      deviceId: "tab",
      deviceName: "Galaxy Tab A",
      transport: "usb",
      peer: "127.0.0.1:50000",
      connectedAtMs: Date.now(),
      kiosk: true,
      tablet: {
        protocolVersion: 5,
        updateOnly: false,
        appVersion: "0.1.0",
        appVersionCode: 10099,
        silentInstall: true,
      },
      update: null,
    },
    // `&wifiUpdate=1`: a kiosk tablet on Wi-Fi receiving an update.
    ...(new URLSearchParams(location.search).get("wifiUpdate") === "1"
      ? [
          {
            id: 2,
            deviceId: "tab-2",
            deviceName: "Galaxy Tab S6",
            transport: "wifi" as const,
            peer: "192.168.1.30:51000",
            connectedAtMs: Date.now(),
            kiosk: true,
            tablet: {
              protocolVersion: 5,
              updateOnly: false,
              appVersion: "0.1.9",
              appVersionCode: 10999,
              silentInstall: true,
            },
            update: {
              state: "sending" as const,
              version: "0.2.0",
              sent: 4_000_000,
              total: 9_000_000,
            },
          },
        ]
      : []),
  ],
  pairing: { state: "idle" },
  pairedDevices: [],
  screenRequest:
    new URLSearchParams(location.search).get("ask") === "1"
      ? { id: 1, deviceName: "Galaxy Tab A", transport: "usb", remembered: true }
      : null,
  screenDevices: [{ deviceId: "tab", name: "Galaxy Tab A", allowedAtMs: Date.now() - 86_400_000 }],
  autoProfile: null,
  secondScreen:
    new URLSearchParams(location.search).get("screen") === "1"
      ? { clientId: 1, deviceName: "Galaxy Tab A" }
      : null,
  usbRefused:
    new URLSearchParams(location.search).get("refused") === "1"
      ? { atMs: Date.now(), pid: 4242, program: "/usr/bin/python3", unverifiable: null }
      : new URLSearchParams(location.search).get("refused") === "unverifiable"
        ? { atMs: Date.now(), pid: null, program: null, unverifiable: "ownersUnknown" }
        : null,
  droppedWifi:
    new URLSearchParams(location.search).get("dropped") === "1"
      ? [{ deviceId: "tab", deviceName: "Galaxy Tab A", atMs: Date.now() }]
      : [],
  outdatedTablets:
    new URLSearchParams(location.search).get("outdated") === "1"
      ? [
          {
            deviceId: "old",
            deviceName: "Galaxy Tab S2",
            transport: "usb" as const,
            atMs: Date.now(),
          },
        ]
      : [],
  usb: {
    // `&adb=missing`: Windows without adb ("Installer adb", see
    // `&tools=gone` for Google having removed the pinned version, `&tools=html`,
    // `truncated`, `changed` or `unexpected` for a download refused as such).
    // `&adb=conflict`: another adb's server; `&adb=unstable`: it keeps stopping;
    // `&adb=chosen`: a location chosen in the settings (automatic search offered).
    // `&adb=old`: Padboard's own copy, older than the pinned version (« Mettre à jour adb »).
    adb:
      params.get("adb") === "missing"
        ? { state: "missing", chosen: null }
        : params.get("adb") === "conflict"
          ? { state: "conflict", path: "/usr/bin/adb", client: 41, server: 40 }
          : params.get("adb") === "old"
            ? { state: "ready", path: "C:\\platform-tools\\adb.exe", version: "1.0.41" }
            : { state: "ready", path: "/usr/bin/adb", version: "1.0.41" },
    serverUnstable: params.get("adb") === "unstable",
    adbChosen: params.get("adb") === "chosen",
    devices:
      params.get("adb") === "missing" || params.get("adb") === "conflict"
        ? []
        : [
            {
              serial: "R52N10ABCDE",
              model: "SM-T580",
              state: { state: "ready" },
              kiosk: { state: "off" },
              app: { name: "0.1.0", code: 10099 },
            },
          ],
  },
  activity: [],
};

const keys = [
  "ControlLeft",
  "ShiftLeft",
  "AltLeft",
  "MetaLeft",
  "KeyA",
  "KeyC",
  "KeyV",
  "KeyT",
  "KeyZ",
  "F13",
  "PrintScreen",
  "MediaPlayPause",
  "AudioVolumeUp",
  "AudioVolumeDown",
];

const hk = (...keys: string[]) => ({ type: "hotkey", params: { keys } });
const presets = [
  { id: "hotkey", group: "system", color: "grey", icon: "Keyboard", action: hk() },
  { id: "copy", group: "system", color: "blue", icon: "Copy", action: hk("ControlLeft", "KeyC") },
  {
    id: "paste",
    group: "system",
    color: "blue",
    icon: "ClipboardPaste",
    action: hk("ControlLeft", "KeyV"),
  },
  { id: "screenshot", group: "system", color: "teal", icon: "Camera", action: hk("PrintScreen") },
  { id: "lock", group: "system", color: "red", icon: "Lock", action: hk("MetaLeft", "KeyL") },
  // `&screen=missing|sharing|pack|mirror`: how the library shows the second
  // screen on a PC that cannot run it, or mirrors.
  {
    id: "secondScreen",
    group: "system",
    color: "blue",
    icon: "MonitorSmartphone",
    action: { type: "secondScreen" },
    screen: {
      missing: {
        unavailable: "missingPackages",
        mirror: false,
        packages: ["gstreamer1.0-pipewire"],
      },
      sharing: { unavailable: "noScreenSharing", mirror: false, packages: [] },
      pack: { unavailable: "mediaFeaturePack", mirror: false, packages: [] },
      mirror: { mirror: true, packages: [] },
    }[new URLSearchParams(location.search).get("screen") ?? ""] ?? { mirror: false, packages: [] },
  },
  { id: "playPause", group: "media", color: "orange", icon: "Play", action: hk("MediaPlayPause") },
  { id: "volumeUp", group: "media", color: "violet", icon: "Volume2", action: hk("AudioVolumeUp") },
  { id: "mute", group: "media", color: "violet", icon: "VolumeX", action: hk("AudioVolumeMute") },
];

/** `&update=available|linux|downloading|failed|notInstalled|ready` previews the updates card. */
function updates() {
  const preview = new URLSearchParams(location.search).get("update");
  const status =
    preview === "available"
      ? { state: "available", version: "0.2.0", installable: true, startsInstaller: false }
      : preview === "linux"
        ? { state: "available", version: "0.2.0", installable: false, startsInstaller: false }
        : preview === "downloading"
          ? { state: "downloading", version: "0.2.0", received: 6_000_000, total: 9_000_000 }
          : preview === "failed"
            ? { state: "failed", error: "signature" }
            : preview === "notInstalled"
              ? { state: "notInstalled", version: "0.2.0" }
              : preview === "ready"
                ? {
                    state: "ready",
                    version: "0.2.0",
                    file: "C:\\Users\\Hugo\\Downloads\\Padboard_0.2.0_x64-setup.exe",
                  }
                : { state: "upToDate", checkedAt: Date.now() };
  return { current: "0.1.0", preferences: { check: true, prereleases: false }, status };
}

/** `&vdd=none|installed|other|refused` previews the extended screen card (Windows). */
function vdd() {
  const preview = params.get("vdd");
  return {
    offered: preview !== null,
    installed: preview === "installed" || preview === "other",
    byPadboard: preview === "installed",
    version: "25.7.23",
    side: "right",
    physicalMonitors: params.has("monitors") ? Number(params.get("monitors")) : null,
  };
}

function gamepadDriver() {
  const preview = params.get("vigem");
  return {
    offered: preview !== null,
    installed: preview === "installed" || preview === "other",
    byPadboard: preview === "installed",
    version: "1.22.0",
    restartPending: preview === "restart",
  };
}

export function install() {
  mockIPC(
    (cmd, args) => {
      switch (cmd) {
        case "get_status":
          return status;
        case "get_editor":
          return editor;
        case "list_keys":
          return keys;
        case "library":
          return presets;
        case "edit":
          return {};
        case "undo":
        case "redo":
          return false;
        case "get_discord":
        case "set_discord":
        case "forget_discord":
          return {
            live: true,
            clientId: "1447000000000000000",
            hasSecret: true,
            authorized: false,
            status: { state: "needsAuthorization", problem: null },
          };
        case "authorize_discord":
          return null;
        case "get_f1":
        case "set_f1":
          return {
            live: true,
            enabled: true,
            port: 20777,
            forward: [20778],
            broadcast: false,
            status: { state: "receiving", format: 2026, supported: true },
          };
        case "get_trucks":
          return {
            games: [
              {
                game: "ets2",
                folder: "/home/me/.local/share/Steam/steamapps/common/Euro Truck Simulator 2",
                steam: true,
                module: { kind: "installed", version: "0.7.0" },
                current: true,
              },
              {
                game: "ats",
                folder: "/mnt/games/American Truck Simulator",
                steam: false,
                module: { kind: "absent" },
                current: false,
              },
            ],
            connected: {
              game: "ets2",
              folder: "/home/me/.local/share/Steam/steamapps/common/Euro Truck Simulator 2",
              module: "0.7.0",
            },
          };
        case "get_obs":
          return {
            available: true,
            enabled: true,
            host: "127.0.0.1",
            port: 4455,
            hasPassword: true,
            status: { state: "connected", version: "5.7.3" },
            scenes: ["Caméra", "Jeu", "Pause"],
            inputs: ["Mic/Aux", "Desktop Audio"],
            sources: {
              Caméra: ["Caméra 1", "Caméra 2", "Mic/Aux"],
              Jeu: ["Capture du jeu", "Caméra 1"],
              Pause: ["Image de pause"],
            },
          };
        case "set_obs":
          return null;
        case "get_autostart":
          return false;
        case "get_screensaver":
          return { enabled: true, delaySeconds: 300 };
        case "test_button":
          return { status: "ok" };
        case "get_locale":
          return new URLSearchParams(location.search).get("lang") === "en" ? "en" : "fr";
        case "plugin:app|version":
          return "0.1.0";
        case "get_updates":
          return updates();
        case "vdd_info":
          return vdd();
        case "install_vdd":
          return new Promise((resolve, reject) =>
            setTimeout(
              () =>
                params.get("vdd") === "refused"
                  ? reject({ code: "refused" })
                  : resolve({ ...vdd(), installed: true, byPadboard: true }),
              800,
            ),
          );
        case "remove_vdd":
          return { ...vdd(), installed: false, byPadboard: false };
        case "set_screen_side":
          return {
            ...vdd(),
            installed: true,
            byPadboard: true,
            side: (args as { side?: string } | undefined)?.side ?? "right",
          };
        case "gamepad_driver_info":
          return gamepadDriver();
        case "install_gamepad_driver":
          return new Promise((resolve, reject) =>
            setTimeout(
              () =>
                params.get("vigem") === "refused"
                  ? reject({ code: "refused" })
                  : resolve({ ...gamepadDriver(), installed: true, byPadboard: true }),
              800,
            ),
          );
        case "remove_gamepad_driver":
          return { ...gamepadDriver(), installed: false, byPadboard: false, restartPending: true };
        case "platform_tools_info":
          return params.get("adb") === "old"
            ? {
                offered: true,
                version: "37.0.4",
                installed: "C:\\platform-tools\\adb.exe",
                installedVersion: "37.0.3",
                outdated: true,
                fromIndex: null,
              }
            : {
                offered: params.has("adb"),
                version: "37.0.4",
                installed: null,
                installedVersion: null,
                outdated: false,
                fromIndex: null,
              };
        case "update_platform_tools":
          return new Promise((resolve, reject) =>
            setTimeout(
              () =>
                params.get("tools") === "busy"
                  ? reject({ code: "inUse", detail: "adb.exe" })
                  : resolve({
                      offered: true,
                      version: "37.0.4",
                      installed: "C:\\platform-tools\\adb.exe",
                      installedVersion: "37.0.4",
                      outdated: false,
                      fromIndex: null,
                    }),
              1200,
            ),
          );
        case "install_platform_tools":
          return new Promise((resolve, reject) =>
            setTimeout(
              () =>
                params.get("tools") === "gone"
                  ? reject({ code: "unavailable", status: 404 })
                  : ["html", "truncated", "changed", "unexpected"].includes(
                        params.get("tools") ?? "",
                      )
                    ? reject({
                        code: "checksum",
                        reason: params.get("tools"),
                        received: params.get("tools") === "truncated" ? 3_145_728 : 8_188_601,
                        expected: 8_188_601,
                      })
                    : resolve({
                        offered: true,
                        version: "37.0.4",
                        installed: "C:\\platform-tools\\adb.exe",
                        installedVersion: "37.0.4",
                        outdated: false,
                        fromIndex:
                          params.get("tools") === "index"
                            ? {
                                version: "37.0.3",
                                size: 8_188_601,
                                sha1: "7fea85bc18d0480bc81d3603952d666f49496e5a",
                                sha256:
                                  "89d108360a3bf2924d3bea837239edaccc22fd6ff5befd3787c4348a9fe4f09d",
                                pinnedSha256:
                                  "de9e8d9a9a3b56d3bbf0a5dc0e3cd5ad6f9b1e6b2e5f0a3c7d4e8f1a2b3c4d5e",
                              }
                            : null,
                      }),
              1200,
            ),
          );
        case "update_usb_tablet":
          return new Promise((resolve) => setTimeout(() => resolve("0.2.0"), 1500));
        default:
          return null;
      }
    },
    { shouldMockEvents: true },
  );
}
