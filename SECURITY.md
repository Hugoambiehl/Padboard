# Security

Padboard lets a tablet send keystrokes and commands to a PC, so its
security matters. Thank you for helping keep it safe.

## Reporting a vulnerability

Please **do not open a public issue**. Report it privately through GitHub:
[Security → Report a vulnerability](https://github.com/Hugoambiehl/Padboard/security/advisories/new).
Describe the problem, the affected version and platform, and how to
reproduce it.

Padboard is maintained by volunteers: expect a first answer within a week.
Once a fix is released, the advisory is published, with credit to you if
you wish.

## Supported versions

Only the latest release gets security fixes. Update both the desktop app and
the tablet app.

## Security model

What Padboard protects, and what it trusts.

**USB connection.** The desktop app listens on `127.0.0.1:47321` only, and
forwards that port to the tablet with `adb reverse`. Connections on this
port are accepted **without pairing**: reaching it requires running code on
the PC, or a device plugged in with USB debugging authorized on the PC.
Up to 0.4, any program running on the PC, under any user account, could
connect to this port and send actions: on a PC used by several people at the
same time, another account could send keyboard shortcuts into your session
while Padboard runs.

**Only the adb server may connect to the USB port (since 0.5).** A real USB
connection always comes from the **adb server** (`adb reverse`). The desktop
checks the process on the other end of each connection to the USB port
(Linux: `/proc/net/tcp`, then the owning process, or the owning account when
the adb server runs under another one, e.g. started with `sudo`; Windows: the
TCP table) and refuses it unless it is the process listening on the adb
server's port. A refused connection is logged with the program and shown in
the USB card; one that cannot be checked is refused too, and both the PC and
the tablet say what to do. This closes the direct path described above.

What remains: the adb server itself accepts commands from any local account
(adb's own design), so on a PC shared between several accounts another
account can still drive the tablet through adb, and through it reach
Padboard. Do not use USB debugging on a PC whose other accounts you do not
trust.

**Second screen (from Padboard 0.5).** It sends the PC's picture
to the tablet
([design](docs/design/second-screen.md#usb-check-the-process-on-the-other-end)):

- The first time a device starts a second screen, Padboard's window comes
  forward and asks (refused by default, and after 60 seconds without an
  answer). The answer is remembered only for a verified connection
  (paired Wi-Fi, or USB that passed the check above); over USB the device
  is recognised by the identifier it announces, so another device plugged
  in through adb could claim it. Allowed devices are listed in
  *Connexions* → *Second écran autorisé*, where they can be removed;
  revoking a pairing removes it too.
- A tablet that reports touches moves and clicks the PC's pointer on the
  shared screen (Linux: the desktop asks once for both the picture and
  remote control; touches that start in the tablet's kiosk exit corner
  are never sent).
- While the screen is shared, the tray icon shows it, with "Arrêter le
  second écran".
- On Windows, the extended screen (a later 0.5 release candidate; until
  then the main monitor is mirrored) will use
  [Virtual Display Driver](https://github.com/VirtualDrivers/Virtual-Display-Driver),
  downloaded on request. Its control channel (a named pipe, VDD's own) is
  open to every local account, without administrator rights: while it is
  installed any of them can change its settings or reload it, and a
  malformed command may crash the driver's host process. Padboard never
  uses that channel (it attaches and detaches the screen through Windows'
  display settings) and can remove the driver.

**Virtual game controller on Windows (from Padboard 0.7).** The *Bouton de
manette* action needs [ViGEmBus](https://github.com/nefarius/ViGEmBus)
1.22.0, downloaded on request (pinned SHA-256, installer signed by Nefarius
Software Solutions e.U.) and installed after one administrator prompt. Its
author archived the project in November 2023: it receives no security fixes.
Like every ViGEmBus install, any local program can use it to create virtual
controllers without administrator rights. Padboard removes it only if it
installed it.

**Euro Truck Simulator 2 / American Truck Simulator (from Padboard 0.7).**
Padboard installs its own module (built from `crates/scs-plugin`, downloaded
from the release and checked against the signed `SHA256SUMS`) into the
game's `plugins` folder, only when asked, and removes it the same way. While
the game runs, the module listens on `127.0.0.1` (a port chosen by the
system) and writes the port and a random token, new at each start, beside
itself (`padboard-session.json`; readable by your account only on Linux).
Only a client sending that token may press the game's controls (horn,
lights…) or read the truck's state. On Windows the Steam folder is usually
writable and readable by every local account: on a PC shared with accounts
you do not trust, another account could read the token while the game runs
and drive the truck. The module only reaches the game's controls, never the
PC's keyboard.

**Commands and HTTP requests (from Padboard 0.6).** A button may run a
program with its arguments, or send an HTTP request:

- A command starts **without a shell** (no quoting, variables or `;`:
  each argument is passed as it is) and runs **only once approved on the
  PC**: the editor shows the commands of a button that are not approved
  yet, and the user approves them there. What is approved is a
  fingerprint of the program, its arguments and its folder, kept in an
  owner-only file; any change needs a new approval, so a command written
  into the configuration by another program, or brought by an imported
  profile, runs nothing until approved. A tablet can only press the
  buttons the PC configured. A command's output goes to Padboard's log,
  never to the tablet.
- Secret header values (a token) are kept apart from the profiles, in
  an owner-only file, sent once by the editor and never shown again;
  they are not logged, and the log shows a request's address without its
  query string.
- **Packs** (profiles or pages shared as files, from 0.6) never carry a
  secret: secret header values are exported empty, and secret ids found
  in a pack are dropped at import. Before import, Padboard lists every
  command, HTTP address and « Ouvrir » target of the pack. Its commands
  wait for approval like any other; an « Ouvrir » from a pack that
  starts a program, a script or an application waits for the same
  approval (web pages and folders are only listed). The packs shipped
  with Padboard live in the repository's `packs/` folder, reviewed like
  the code.

**Wi-Fi connection** (off until the user turns it on).

- TLS on port 47322, with a self-signed certificate. The tablet pins the
  SHA-256 of the PC's public key at pairing and refuses any other key
  afterwards.
- Pairing needs a 6-digit code shown on the PC on demand. The code is
  single-use, expires after 2 minutes, and allows 5 attempts. Both screens
  show a 60-bit fingerprint of the PC's key to compare, against a
  machine-in-the-middle during pairing.
- The tablet then gets a 32-byte random token. The PC stores only its
  SHA-256 and compares it in constant time; tokens are revocable from the PC.
- Before authentication a client may only ask to pair. Unauthenticated
  connections are capped and time out, so pairing attempts cannot lock a
  paired tablet out.

**Both ports** refuse WebSocket handshakes that carry an `Origin` header, so
a web page open on the PC cannot drive Padboard.

**On the PC.** The configuration files that hold secrets (TLS key, tokens,
OBS password, HTTP header secrets, approved commands) are readable by their owner only. On Linux, keyboard
shortcuts go through `/dev/uinput`. The documented udev rule gives access to
the user of the active local session only, but then any program in that
session can create a virtual keyboard, as on X11
([details](docs/install-linux.md#2-allow-keyboard-shortcuts-uinput)).

**Releases.** The tablet APK, the desktop updates and the checksums
(`SHA256SUMS`) are signed on the maintainer's PC, with keys that never go
to CI; the apps refuse anything else. The Windows installer has **no
Authenticode signature** (no code signing certificate for now): SmartScreen
warns on first launch, and Padboard never starts an installer by itself. It
downloads it, checks its signature and checksum, then shows it for the user
to run. Check a manual download with the release's `SHA256SUMS`.

**Kiosk mode.** On the tablet, Padboard becomes the device owner. It can
leave this role at any time: from the PC, or by holding the bottom-left
corner for 5 seconds, then confirming. It requests no other permission than the network.

**Not in scope.** Padboard does not protect against malware already running
on the PC, or someone with physical access to an unlocked PC or tablet.
