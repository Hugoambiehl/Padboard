# Plugins: external states and actions (#40)

Status: **decided by Hugo on 2026-12-08** (see « Decisions » at the end).

Inputs: the research posted on #92 (Discord), #93 (ETS2 / ATS) and #40
(F1 25 and Project Aeternum), 2026-12-08.

## What we need

Three integrations are asked for in 0.7. None of them can be done by
keyboard shortcuts alone:

| Integration | States (buttons show them) | Actions | Where the data comes from |
|---|---|---|---|
| Discord (#92) | muted, deafened | mute, deafen (toggle / on / off) | Discord's local RPC (IPC socket), with the user's own Discord application |
| F1 25 / 26 (#40) | flags, safety car / VSC, lap, position, DRS, fuel… | none (the game takes no commands) | UDP packets from the game (one destination, port 20777 by default), possibly relayed to Aeternum |
| ETS2 / ATS (#93) | lights, beacons, parking brake, cruise control, speed, fuel, navigation… | lights, indicators, horn… through an SDK input device the player binds once | a native module loaded **by the game** (SCS SDK 1.17, MIT) |

What they have in common:

- **Each one is a source of states and, for two of them, a target of
  actions.** OBS already works that way in the core (`obs.rs`): a task
  owns the connection, publishes `SystemState.obs`, and buttons resolve
  their look from it (`appearance.rs`). The tablet never knows where a
  state comes from.
- **ETS2 / ATS needs code inside the game's process.** It is the only
  integration that cannot live in Padboard: SCS loads a DLL / SO from
  the game's `plugins` folder. Whatever we choose, that piece is a
  separate binary, downloaded on demand and installed in the game's
  folder.
- **None needs anything installed beside Padboard** (« one install
  only »): Discord and the games are what the user already has; the SCS
  module is ours, downloaded by Padboard.

## The pieces, whatever the option

**Declaration.** Each integration declares:
- its **actions**: an id (`discord.mute`), parameters (a small schema:
  mode toggle / on / off, a choice from a list, a number), texts in
  English and French;
- its **states**: an id (`discord.muted`, `ets2.lights.low`,
  `f1.flag`), a type (on / off, a value from a list, a number, a short
  text);
- its **status**: not set up, waiting for the app or game, connected,
  error (with a code the UI translates).

**Buttons.** A button's action stays an `Action`. A new kind,
`Action::Integration { id, action, params }`, is read leniently like any
action (`read_lenient`). A button **subscribes** to a state by its action (a mute button follows
`discord.muted`, like the microphone button follows the audio state),
or, for a state with no action (F1's flag), through a new « Afficher un
état » action that only shows a state and does nothing when pressed.
Resolution stays in `appearance.rs`: the tablet gets the same
`button:update` as today. **No protocol change for on / off and list
states.** Numbers and texts (speed, lap) shown as the button's subtitle
need no protocol change either; a real gauge does (see #82 below).

**States are pushed, never polled by buttons.** Each integration
publishes changes; `SystemState` gets one `Observed<…>` per integration,
and the existing diff sends only the buttons whose look changed. F1
sends 20–60 packets a second: the integration keeps the last values and
publishes at most **10 changes a second** (the tablet's rule: nothing
drawn that the eye cannot follow).

**Settings and secrets.** One owner-only JSON file per integration
(`discord.json` holds the user's application id and secret, like
`obs.json`), edited in the connections view, never in a pack (packs
already drop secrets).

**Simulated test mode.** Each integration has a fake source (a file like
`state.json`, a `fake-discord` / `fake-f1` example like `fake-obs`) so
the e2e tests never touch the real Discord or a real game.

## Option A: built into Padboard (like OBS)

Each integration is a Rust module of the desktop crate, behind one
internal trait:

```rust
trait Integration: Send {
    fn declaration(&self) -> Declaration;           // actions, states, texts
    fn run(&mut self, states: StatePublisher);      // owns its connection
    fn perform(&self, action: &str, params: &Value) -> Result<(), ActionError>;
}
```

- Discord: IPC client (Unix socket / named pipe `discord-ipc-0`), our
  own small JSON framing, like the OBS client. Done in 0.7
  (`integrations/discord/`, guide `docs/discord.md`): mute and deafen
  as toggles only for now.
- F1: a UDP socket, the packet structs of EA's spec (only the packets we
  use), the optional relay to local ports (#40 research: the game has one
  destination; relaying untouched packets to Aeternum costs a few µs
  each). Done for 0.7.0-rc.2 (`integrations/f1/`, guide `docs/f1.md`):
  off by default, `127.0.0.1` only (every address when « Receive the broadcast too » is ticked), formats 2025 and 2026 read, any format relayed, a port another program holds never shared.
- ETS2 / ATS: the core side reads the game module's channel; the game
  module itself is the only separate binary (see « The SCS module »).

**Cost:** low to medium. One trait, three modules, one editor form per
integration (or a generic form from the declaration), one new action
kind. Same tooling as today (Rust, cargo-deny, CI).
**Limits:** every integration ships in Padboard, even unused (a few
hundred KB each, idle until set up); a crash in one is a crash of
Padboard (mitigated: each runs in its own task, like OBS, and parses
untrusted input with bounds); no third-party plugins.

## Option B: plugins as separate processes

Each plugin is its own executable that Padboard starts, talking over a
local authenticated channel with a JSON protocol (« plugin protocol »,
versioned in `crates/protocol`, separate from the tablet's).

- **Channel:** a Unix socket (`0600`, in the config dir) on Linux, a
  named pipe with an ACL for the current user only on Windows. The OS
  checks who connects; on top, Padboard passes each process a one-time
  token on its standard input (never on the command line, never in a
  file another program reads). No TCP port, so no `Origin` or LAN
  question.
- **Lifecycle:** Padboard starts the plugins that have a set-up button,
  restarts a crashed one with a backoff (1 s → 1 min), stops them on
  exit; a plugin silent for 20 s is restarted (same heartbeat as
  tablets).
- **Messages:** `hello` (declaration), `state` (changes), `perform` /
  `result`, `settings` (Padboard keeps them; a plugin never writes the
  config), `log`.
- **Distribution:** official plugins are built in our CI for Windows and
  Linux, attached to Padboard's release, **downloaded on demand** from
  the editor (version + SHA-256 pinned in Padboard's code and the
  minisign signature of the release key checked, like the tablet APK),
  stored in `<config>/plugins/<id>/<version>/`.

**Cost:** high. A second protocol with its fixtures and tests, process
supervision on two systems, named pipe ACLs, a per-plugin build and
signing in CI and `sign-release.sh`, download and update UI, generic
editor forms. Roughly the work of #37 + #47 + #38 together before the
first integration works.
**Gains:** crash isolation; plugins could be written in any language;
the door to third-party plugins.
**Risks:** a third-party plugin is code running as the user. Padboard
would have to show it as such and never load one silently. Shipping
that safely (review, signature, update) is a project of its own.

## Option C (recommended): A now, the door to B kept open

Build the three integrations **in the core behind the `Integration`
trait** (option A), but shape the trait as the future plugin protocol:
`Declaration`, state changes and `perform` / `result` are plain
serialisable structs. If one day a third-party plugin is wanted, an
`ExternalIntegration` that speaks that protocol to a process is added
next to the built-in ones, without touching buttons, appearance or
the editor.

Why:
- the three integrations asked for are small, all free, and need no
  dependency beyond what the core has (tokio, serde, the IPC / UDP
  sockets of std / tokio);
- « one install only » and « downloaded on demand » are already
  satisfied by the core; only the SCS module must be downloaded, and it
  must be in any option;
- the cost of option B buys isolation and third-party plugins, which
  nobody asked for yet, and opens a security question (running others'
  code) the project has no answer to yet.

**Cost estimate for 0.7:** trait + action kind + generic form + test
fakes ≈ the size of #77; then Discord ≈ OBS's first version (minus the
startup subtleties), F1 ≈ half of it, ETS2 ≈ the largest (the SCS module
and its installation below).

## The SCS module (needed in every option)

- **What it is:** a tiny native library (GPL-3.0-or-later, our code;
  SCS's SDK headers are MIT, their notice kept), built in our CI for
  Windows x64 and Linux x64, attached to the release, downloaded on
  demand with pinned SHA-256 + minisign signature.
- **What it does, and nothing else:** registers telemetry callbacks and
  an **input device** (SDK Input API, since 1.14: « basic support for
  adding custom simple input devices… for use cases like additional
  button boxes »), and relays both ways over a local channel. It never
  blocks the game's thread: callbacks copy values into a buffer, a
  thread of its own does the I/O; if Padboard is away, the data is
  dropped.
- **Channel:** a Unix socket / named pipe as in option B, from inside
  the game's process (same user).
- **Installation:** Padboard finds the game through Steam
  (`libraryfolders.vdf`, app ids 227300 ETS2 and 270880 ATS) or a folder
  the user picks, and copies the library to `bin/win_x64/plugins` /
  `bin/linux_x64/plugins` after a dialog that says what it does and that
  the game will show a notice about SDK plugins at launch (community
  reports; SCS does not document it). Never the `HKLM` registry route
  (administrator). « Retirer » deletes it; an update replaces it when
  the game is closed (the file is locked while it runs on Windows).
- **Multiplayer:** TruckersMP's rules never mention SDK plugins, and SCS
  says nothing about them for Convoy. The docs will say so and point to
  TruckersMP's support until they answer; no claim of « allowed ».
- **Linux:** only the native Linux game. Under Proton the game loads the
  Windows DLL; that case is left out at first.
- **Commands through the input device:** the player binds « Padboard »
  buttons once in the game's controls, as for a button box. That
  replaces the `trucks` pack's shortcuts and does not need the virtual
  controller of #41 for these games.

## Discord specifics (#92)

- Path without Discord's approval: **the user's own Discord application**
  (owner = tester), id + secret given in the connections view, guided
  step by step. Before any code, a manual test must show that such an
  application still gets `rpc.voice.read` / `rpc.voice.write`, and
  whether PKCE avoids keeping the secret.
- Only one app may change voice settings at a time (Discord locks them):
  the UI says so when another app holds them.
- Snap / Flatpak Discord: the IPC socket lives in their own runtime
  folders; look there too.

## Car mode (#82) without #48?

#82 needs two things: game data (this proposal) and large tiles with
live values (speed, gear, gaps).

- **What fits without #48:** a car-mode profile made of today's buttons,
  where values are shown as the button's label or subtitle (« 87 km/h »,
  « P4 », « DRS ») and states as the active look. No protocol change,
  works on the SM-T580 as it is. A pack can provide it per game.
- **What does not:** gauges, bars, big numbers filling a tile, a layout
  of tiles of different sizes. That is #48's layout work, plus a
  protocol addition (a value widget sent at ≤ 10 Hz).

**Answer:** #82 can hold in 0.7 **in its reduced form** (a car-mode pack
on today's buttons, fed by the integrations), once option C's states
work. The full dashboard waits for #48 (0.8) so the tile layouts are
designed once.

## Decisions (Hugo, 2026-12-08)

1. **Option C**: integrations built into the core behind the
   `Integration` trait, shaped as a future plugin protocol. No external
   plugin processes for now.
2. **#82 in 0.7, reduced**: a car-mode pack on today's buttons, values
   shown as the button's subtitle. The real dashboard stays with #48.
3. **ETS2 / ATS: our own SCS module** (MIT SDK headers, our code), with
   the SDK's **input device**, so the trucks pack needs no keyboard
   shortcut in the game any more. Downloaded and installed on demand in
   the game's folder, removable.
4. **#41 on Windows: ViGEmBus**, downloaded on demand like adb (version
   and SHA-256 pinned, signature checked, an honest dialog saying the
   project is archived). Checked on the Windows PC before any code.
5. **Discord (#92): no shortcut at all.** Each user's own Discord
   application (local RPC, voice scopes granted to the app's owner),
   after a trial on Hugo's PC. If the trial fails, stop and report.
