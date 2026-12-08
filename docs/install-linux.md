# Install Padboard on Linux

A `.deb` package for **Ubuntu 22.04+ and Debian 12+** (x86-64), on X11 or
Wayland. You also need an Android tablet with the Padboard app
([tablet guide](install-tablet.md)).

## 1. Install the desktop app

Download `Padboard_<version>_amd64.deb` and `SHA256SUMS` from the
[latest release](https://github.com/Hugoambiehl/Padboard/releases/latest),
then:

```sh
sha256sum --check --ignore-missing SHA256SUMS
sudo apt install ./Padboard_<version>_amd64.deb
```

Start it from the applications menu (*Padboard*). The app speaks English or
French, following the system language.

## 2. Allow keyboard shortcuts (uinput)

Padboard types keyboard shortcuts through a **uinput virtual keyboard**,
which works on X11 and Wayland, in every application. It needs write access
to `/dev/uinput`. Without it, the app runs but shortcut buttons fail with an
error pointing here.

Padboard does **not** ask you to join the `input` group (that would let
programs read every input device, your keyboard included). Instead, a udev
rule tags `/dev/uinput` with `uaccess`: systemd-logind then gives access to
the user of the **active local session** only, and takes it back when the
session ends or another user switches in.

Install the rule once:

```sh
echo 'KERNEL=="uinput", SUBSYSTEM=="misc", TAG+="uaccess", OPTIONS+="static_node=uinput"' \
  | sudo tee /etc/udev/rules.d/70-padboard-uinput.rules
sudo udevadm control --reload-rules
sudo udevadm trigger --sysname-match=uinput
```

No reboot or logout is needed. Check it: `getfacl -p /dev/uinput` must list
your user with `rw-`.

- The file name must sort before `73-seat-late.rules`, where `uaccess` tags
  become permissions: hence `70-`.
- `static_node=uinput` makes `/dev/uinput` exist at boot, before the `uinput`
  module is loaded.

> With this rule, any program running in your session can create a virtual
> keyboard and type keys (it cannot read your real keyboard): the same trust
> level as an X11 session.

To remove it:

```sh
sudo rm /etc/udev/rules.d/70-padboard-uinput.rules
sudo udevadm control --reload-rules
sudo udevadm trigger --sysname-match=uinput
```

Keys are stored by **physical position**: a shortcut recorded on an AZERTY
keyboard is the same keys on a QWERTY one.

## 3. Notification area

Padboard lives in the notification area: closing the window keeps it running
for the tablet, and its icon opens the editor again or quits. To start it
with your session: *Connections* (the tablet pill at the top right) →
*Startup* → *Start Padboard when I sign in*.

On **GNOME** the icon needs the *AppIndicator and KStatusNotifierItem
Support* extension: Ubuntu ships it on; on other distributions install it
(`gnome-shell-extension-appindicator` on Debian) and turn it on in
*Extensions*. Without any notification area, closing the window quits
Padboard, as a regular app.

## 4. Connect the tablet over USB

USB needs no pairing and no network.

1. **adb** carries the connection over the cable. It comes with Padboard:
   the `.deb` depends on your distribution's `adb` package (built from the
   Android Open Source Project, Apache-2.0), so `apt` installed it with
   Padboard (from Ubuntu's *universe* component, on by default). Padboard
   finds it in the `PATH`; another one can be chosen in *Connections* →
   *USB devices*.
2. On the tablet, turn on **USB debugging** (see the
   [tablet guide](install-tablet.md#usb-debugging)), plug it in and accept
   the *Allow USB debugging?* prompt.
3. *Connections* → *USB devices* reads *Ready: port 47321 redirected* and the
   tablet connects by itself.

If the row says *Access to the device denied*, your system lacks the udev
rules for Android devices (`apt` installs them with `adb` unless
recommended packages are turned off):
`sudo apt install android-sdk-platform-tools-common`.

### Several adb on the same PC

Every adb program on a PC shares **one adb server** (TCP port 5037),
started by the first one used. Several adb can live together (Padboard's
and Android Studio's, for example) as long as they speak the same server
version: the first line of `adb version` ends with the same number
(`1.0.41`). Two different versions stop each other's server at every
command, which cuts the USB connection (and the other tools' devices).

- Padboard checks it: when the running server is another adb's version,
  the *USB devices* card says so and Padboard leaves that server alone;
  when the server keeps stopping (3 times within a minute), the card says
  another program stops it.
- Fix: use **one adb** everywhere. In Padboard, *Choose the adb
  location…* and pick the same `adb` as your other tools (for Android Studio: `~/Android/Sdk/platform-tools/adb`), or
  update them all to the same version.
- If two tools start the server at the same moment, one of the two adb
  processes stops with an error (Ubuntu may then show *Ubuntu has experienced an internal error* for `adb`: you can click *Don't send*); the other server works, nothing
  else is needed. Padboard waits a second before starting the server
  itself, to make this rarer.

## 5. Or connect it over Wi-Fi

1. In Padboard, click **Pair a device** → **Turn on Wi-Fi**. If a firewall
   is on (`ufw`), allow TCP 47322 and mDNS (UDP 5353) from your local network.
2. On the tablet, pick your PC in the list (or type its address), then type
   the 6-digit code shown on the PC. **Check that both screens show the same
   fingerprint** (`XXXX-XXXX-XXXX`): if they differ, cancel.
3. The tablet then reconnects by itself, and switches between USB and Wi-Fi
   without a gap.

## Good to know

- **Media buttons** drive the player that is playing (MPRIS: Spotify,
  browsers, VLC…), else send the media key.
- **Volume and microphone** go through PulseAudio or PipeWire
  (`pipewire-pulse`, the default on recent Ubuntu and Debian).
- **Lock** uses `loginctl lock-session`.
- **Game controller buttons** (*Bouton de manette*): the first one pressed
  adds a uinput virtual controller, seen by games as a wired Xbox 360
  controller (same `/dev/uinput` access as shortcuts). Bind its buttons in
  the game's controls; it stays until Padboard quits. Some games only look
  for controllers when they start: press one button before starting them.
- **Profiles that follow an application** (profile menu → *Applications
  liées…*): on an X11 session the tablet follows the window in front. On
  Wayland (GNOME's default) no application may know which window is in
  front: the profile shows while its program runs, and goes back when
  it closes. A Flatpak application runs inside its sandbox: type its
  program's name, as `ps` shows it.
- **OBS Studio**: *Tools* → *WebSocket Server Settings* → *Enable WebSocket
  server*, then copy the port and password into *Connections* → *OBS Studio*.
- The configuration and the log of the last launch (`padboard.log`, the
  launch before it in `padboard.log.1`) are in
  `~/.config/io.github.hugoambiehl.padboard/`.
- **Shared PCs**: only the adb server may connect to the USB port, but
  adb itself accepts commands from any local account: on a PC used by
  several accounts at the same time, another account could reach the
  tablet, and through it Padboard, while it runs ([SECURITY.md](../SECURITY.md)).

## Second screen

The *Second écran* button shows the PC on the tablet that pressed it:
an extra screen on GNOME (other desktops with screen sharing should
work; where the desktop cannot add a virtual screen, the tablet mirrors
an existing one, and the library says so). Touch the picture to use the
mouse: tap to click, hold for a right click, drag, two fingers to
scroll. Hold a volume key on the tablet, or press *Arrêter* on the PC,
to go back to the buttons.

Two questions the first time: Padboard asks on the PC whether this
device may show your screen (a notification and its window), then the
desktop asks whether Padboard may share the screen and control the
pointer. The desktop remembers its answer until you revoke it in the
system settings.

When the button is greyed out in the library, it says why and what to
install.

The picture is encoded in **H.264 by the graphics card** when it can,
else in VP8 by the processor (about half a core at 60 frames per second).
For H.264 you need:

- GStreamer's `va` plugin: on Ubuntu 26.04 and later,
  ```sh
  sudo apt install gstreamer1.0-plugins-extra
  ```
  (recommended by the package, so usually already there); on Ubuntu
  24.04 and Debian 12 it is in `gstreamer1.0-plugins-bad` (about 120 MiB
  with what it pulls in). Ubuntu 22.04's GStreamer is too old: VP8 only.
- A VA-API driver that encodes H.264: Mesa's (`mesa-va-drivers`, AMD) or
  Intel's (`intel-media-va-driver`), usually installed with the desktop.

Check with `gst-inspect-1.0 vah264enc`: if it prints the element's
details, H.264 is used; *No such element* means VP8. Padboard writes
what it found in its log at startup (`second screen available`, with
the encoders, or `second screen unavailable` and why).

## Uninstall

Turn *Startup* off if you enabled it, quit Padboard, then
`sudo apt remove padboard`. Your configuration stays in
`~/.config/io.github.hugoambiehl.padboard/`; delete that folder to remove it.
