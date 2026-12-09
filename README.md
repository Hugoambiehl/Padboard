<p align="center">
  <img src="assets/icon/padboard.svg" width="96" height="96" alt="">
</p>

# Padboard

Turn an Android tablet into a touch control surface for your PC: a grid of
buttons that run keyboard shortcuts, control the media and the sound, open
apps and websites, or drive OBS Studio. Like a stream deck, with a tablet
you may already have.

- **Desktop app** for Windows 10/11 and Linux: you design the buttons there,
  and it runs the actions.
- **Tablet app** for Android 7.0+ (from 0.3; 8.0+ up to 0.2.x): it shows the buttons and nothing else, and
  can lock a dedicated tablet in kiosk mode.
- Over a **USB cable** (no setup) or **Wi-Fi** (encrypted, paired once with
  a code). No account, no cloud, no ads, no tracking: the PC and the tablet
  only talk to each other, apart from the PC looking for new versions on
  GitHub (which you can turn off).
- Free software (GPL-3.0-or-later), built only with free and open-source
  tools and libraries.

![The editor on the PC and the grid on the tablet](docs/images/padboard.png)

## Install

Download the latest version from the
[releases page](https://github.com/Hugoambiehl/Padboard/releases/latest),
then follow the guide for your system:

- [Windows](docs/install-windows.md): `Padboard_<version>_x64-setup.exe`.
  For USB, Padboard can download Google's `adb` for you (optional, under
  Google's license; Wi-Fi needs nothing else)
- [Linux](docs/install-linux.md) (Ubuntu 22.04+, Debian 12+): `Padboard_<version>_amd64.deb`
  (installs `adb` with it, from your distribution)
- [The tablet](docs/install-tablet.md): `padboard-<version>.apk`, then USB
  or Wi-Fi, and kiosk mode

### Updates

The desktop app looks for a new version at launch, then once a day: it
asks GitHub for the list of Padboard releases, and sends nothing about
you or your PC (GitHub sees the request, like any web page visit). Turn it
off, or ask for test versions (release candidates), in the connections
view, **About** card. On Windows, **Install** downloads the new version,
checks it against a signature made by the maintainer for that exact
version, then opens its installer. The installer is not signed for
Windows yet: if your antivirus blocks it, see
[the Windows guide](docs/install-windows.md#if-your-antivirus-blocks-padboard). On Linux, the app shows the new
version and its page: install the `.deb` by hand.

### If Wi-Fi does not connect

Over Wi-Fi, the PC and the tablet must be able to reach each other
directly: guest networks, repeaters and some mesh networks (PC and tablet
on different nodes) prevent it. Use the USB cable, connect the PC with an
Ethernet cable, or put both on the same access point. Details:
[tablet guide](docs/install-tablet.md#if-the-tablet-sees-the-pc-but-cannot-connect).

## What the buttons can do

| Action | Details |
|---|---|
| Keyboard shortcut | Any key combination, recorded in the editor (keys are stored by physical position) |
| Media | Play/pause, next, previous, stop: the player that is playing, else the media key |
| Volume | Up, down, set to a level, mute the sound output |
| Microphone | Mute or unmute the default microphone |
| Open | Launch an application, open a file or a folder, or a website |
| Lock | Lock the session |
| Pages and folders | Swipe between pages; a button opens a folder of more buttons |
| Multi action | Several actions in a row, with pauses |
| OBS Studio | Switch scenes, start or stop recording and streaming, mute an audio input |
| Euro Truck Simulator 2 / American Truck Simulator | The truck's controls (indicators, lights, horn, cruise control, engine…) and its speed, fuel and navigation, through Padboard's own game module: no shortcut to set up ([guide](docs/ets2-ats.md)) |
| Discord | Mute the microphone or Discord's sound, with their real state, through Discord's local API and your own Discord application: no shortcut ([guide](docs/discord.md)) |
| F1 25 | Flags, safety car / VSC, lap, position, DRS and fuel read from the game's telemetry, relayed untouched to Project Aeternum or another program ([guide](docs/f1.md)) |
| Second screen | The tablet shows the PC and works as a touch mouse: an extra screen on Linux (GNOME; other desktops with screen sharing should work, a mirror where no virtual screen is available), the main monitor mirrored on Windows. The PC asks before a device shows its screen for the first time |

Buttons show the PC's state live: the microphone or the sound muted, the
media playing, the active OBS scene, REC and LIVE, Discord's microphone and sound, the truck's lights, F1 25's flags and laps. Each button has a label,
an icon (from [Lucide](https://lucide.dev)) and a color; profiles keep
several sets of pages, and the tablet shows the one you pick. Packs
share them: Padboard comes with packs for Euro Truck Simulator 2 /
American Truck Simulator, Discord, F1 25, OBS and Project Aeternum, and any
profile or page can be exported to a file and imported on another PC
([packs/](packs/README.md)).

Windows and Linux (X11 and Wayland) run the same actions; the guides list
the few differences.

## How it works

The desktop app is the brain: it keeps the configuration, runs the actions
and serves the tablet over WebSocket. The tablet only draws what it
receives and sends the presses back.

- **USB**: the desktop app forwards a local port to the tablet through
  `adb reverse` as soon as the tablet is plugged in. The cable is the proof
  of trust: no pairing.
- **Wi-Fi** (off until you turn it on): TLS, a 6-digit code to pair, and
  the tablet then pins the PC's public key. Both screens show the key's
  fingerprint during pairing, to compare.

Details and the security model: [SECURITY.md](SECURITY.md).

## Languages

English and French, following the language of the PC and of the tablet.

## Contributing

Bug reports, ideas and pull requests are welcome: see
[CONTRIBUTING.md](CONTRIBUTING.md), and [docs/development.md](docs/development.md)
to build and test from the sources. Changes between versions:
[CHANGELOG.md](CHANGELOG.md).

## Code signing policy

Every release file is built from this repository by the
[release workflow](.github/workflows/release.yml) on GitHub Actions, from a
tagged commit, and checksums are published with it (`SHA256SUMS`).

- **Tablet app**: the APK built by the workflow is signed on the
  maintainer's PC with the project's release key, which never leaves it
  (certificate SHA-256 in [docs/release-signing.md](docs/release-signing.md)).
- **Updates**: the desktop's in-app updates and the checksums are also
  signed on the maintainer's PC, with a separate key bound to each
  version (`scripts/sign-release.sh`); the app refuses anything else.
- **Windows installer**: not signed with Authenticode. The request for a
  free certificate (SignPath Foundation) was declined for now (the program
  is for more visible projects; it can be asked again later). Windows
  SmartScreen therefore asks for confirmation on first launch, and the app
  never starts an installer by itself: it downloads and checks it, then
  shows it for you to run. Each installer is submitted to antivirus makers
  as a possible false positive before it is published.

Team roles:

- Authors and committers: [Hugo Ambiehl](https://github.com/Hugoambiehl)
- Reviewers (changes from contributors): [Hugo Ambiehl](https://github.com/Hugoambiehl)
- Approvers (each signed release): [Hugo Ambiehl](https://github.com/Hugoambiehl)

**Privacy**: this program will not transfer any information to other
networked systems unless specifically requested by the user or the person
installing or operating it. The desktop app talks to your own tablets
(over USB, or over Wi-Fi once you turn it on and pair them), to OBS Studio
if you configure it, to its own module in Euro Truck Simulator 2 / American
Truck Simulator if you install it (on the PC only), and to GitHub to look for new versions: it downloads
the list of releases at launch and daily (nothing about you or your PC is
sent; turn it off in the **About** card) and, when you ask for it, the
update. The tablet app only talks to the PC it is paired with.

## License

Padboard is free software: you can redistribute it and/or modify it under
the terms of the **GNU General Public License, version 3 or later**
([LICENSE](LICENSE)). It comes with no warranty.

Third-party components keep their own licenses, all compatible with the GPL:
Rust crates, npm packages and Android libraries (MIT, Apache-2.0, ISC, BSD,
MPL-2.0…), the [Inter](https://rsms.me/inter/) and
[Space Grotesk](https://fonts.floriankarsten.com/space-grotesk) fonts (SIL
Open Font License 1.1) and the [Lucide](https://lucide.dev) icons (ISC). Both
apps list them with their license texts (*About* → *Licenses*).
