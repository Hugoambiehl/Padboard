# Set up the tablet

Any Android tablet running **Android 7.0 or later** works (Padboard 0.3
and later; up to 0.2.x, Android 8.0 or later); no Google services are
needed. A dedicated tablet works best: Padboard can lock it in
**kiosk mode** so it only ever shows your buttons. Install the desktop app
first ([Windows](install-windows.md), [Linux](install-linux.md)).

## Install the app

Download `padboard-<version>.apk` from the
[latest release](https://github.com/Hugoambiehl/Padboard/releases/latest)
(check it against `SHA256SUMS`), then either:

- **From the PC** (USB debugging on, see below):
  `adb install padboard-<version>.apk`;
- **On the tablet**: open the APK from the browser or a file manager and
  allow that app to *install unknown apps* when Android asks (Android 7:
  turn on *Settings → Security → Unknown sources* instead).

### "There was a problem parsing the package"

Android shows this when it cannot install the APK at all, most often
because the tablet's Android is **older than the app needs**: check
*Settings → About tablet → Android version*. Padboard 0.3 and later need
**Android 7.0**; 0.2.x needed Android 8.0. `adb install` says it plainly:
`INSTALL_FAILED_OLDER_SDK`. Android checks this before opening the app, so
Padboard cannot show a message of its own.

The other causes: a download that was cut (compare the file with
`SHA256SUMS`, download it again) or an APK opened from an app that is not
allowed to install apps.

### Updates

**From the Padboard app on the PC** (from version 0.2 on): when the tablet
has an older version than the PC, plug it in over USB and click **Update
to X** next to it in the connections view, **USB devices** card. The PC
downloads the tablet app of its own release from GitHub, checks it
against the release's `SHA256SUMS`, which is signed for that exact version
(see [releasing.md](releasing.md)), then installs it over the existing
app: your pairing and settings are kept, and Android itself refuses an
APK signed with another key or an older version.

**Over Wi-Fi, in kiosk mode only**: a tablet in kiosk mode connected over
Wi-Fi gets the same button in the **Connected tablets** card. The PC
sends the checked APK over the encrypted connection; the tablet checks it
again (same package, newer version, signed with the same key as the
installed app, the release key for release builds) and installs it
without asking, as the device owner. It shows the progress and restarts
Padboard by itself. A tablet that is not in kiosk mode is updated over
USB only. This works whatever the versions, as long as the tablet runs
Padboard 0.2 or later; older ones are updated over USB once.

By hand, updates install like the first time, over the existing app
(`adb install -r …`): your pairing is kept. Every release is signed with the same key; its
certificate's SHA-256 is
`63:7B:B3:C0:7A:1B:C2:A0:C1:0D:92:F4:15:2E:F9:C9:2F:BF:00:C9:D5:10:B3:E7:2F:63:F7:C2:E3:DC:FA:46`
(`apksigner verify --print-certs padboard-<version>.apk`).

## USB debugging

USB is the simplest connection: no pairing, no network, and the tablet
charges. It needs USB debugging:

1. *Settings* → *About tablet* → *Software information* → tap *Build number*
   seven times ("You are now a developer").
2. *Settings* → *Developer options* → turn on *USB debugging*.
3. Plug the tablet into the PC and accept *Allow USB debugging?* (tick
   *Always allow from this computer*).

The menu names vary a little between brands. Padboard on the PC then
redirects the connection over the cable by itself and the tablet connects:
the pill at the top right reads *USB*.

## Wi-Fi

Without the cable, the tablet connects over Wi-Fi (TLS encryption, PC and
tablet on the same network). Pair it once:

1. On the PC: **Pair a device** → **Turn on Wi-Fi**: a 6-digit code shows up.
2. On the tablet: pick the PC in the list (or *Type the PC's address*), then
   type the code.
3. **Check that both screens show the same fingerprint** (`XXXX-XXXX-XXXX`).
   If they differ, cancel: another device is pretending to be your PC.

The tablet then finds the PC by itself, reconnects after a cut, and switches
to USB when you plug the cable in (and back to Wi-Fi when you unplug it).
A tablet is paired with one PC; tap the pill at the top right for *Pair
another PC*.

### If the tablet sees the PC but cannot connect

Over Wi-Fi, the PC and the tablet must **reach each other directly**, not
only the Internet. Some networks prevent it while both devices work
normally otherwise:

- **guest networks** and networks with *client isolation* (or *AP
  isolation*);
- **repeaters**, and some **mesh** networks when the PC and the tablet are
  on different nodes (seen with a Starlink mesh: the PC on a mesh node,
  the tablet on the main router).

The tablet then lists the PC (it is announced on the network) but the
connection fails or keeps dropping. To check from the PC:
`ping <tablet address>` (the tablet's address is in Android's Wi-Fi
settings, *Network details*): it must answer without losses.

Fixes, from the simplest:

- use the **USB cable** (no network needed at all);
- connect the PC with an **Ethernet cable** to the main router;
- put both on the **same access point** (for a mesh: the same node), and
  not on a guest network;
- turn *client isolation* off in the router's settings.

## Using it

- **Swipe** to change page; folders open over the grid and close with the
  back button.
- Buttons react when you touch them, and run when you lift your finger
  without swiping (or when you hold them still).
- Buttons show the PC's state: microphone muted, sound muted, playing, OBS
  scene, REC, LIVE.
- The **screensaver** (set on the PC: *Connections* → *Tablet screensaver*)
  dims the tablet to a clock after a while; the first touch only wakes it.
- If the PC goes away, the grid stays, dimmed, while the tablet looks for it.
- **Second screen**: a *Second écran* button shows the PC; touch the
  picture to use the mouse (tap, hold for a right click, drag, two
  fingers to scroll). **Hold a volume key** to go back to the buttons. In
  kiosk mode the bottom-left corner still leaves kiosk mode (touches that
  start there never reach the PC); leaving kiosk mode ends the second
  screen: the app reopens on its buttons, press *Second écran* again.
- *About and licenses*: from the setup screen, or the menu of the pill.

## Kiosk mode

For a tablet dedicated to Padboard: the app becomes the tablet's **device
owner**. It stays on screen (no home, recent apps, notifications or status
bar; the power menu still works), is the home screen (it starts at boot),
turns the lock screen off and keeps the screen on (the screensaver dims it).

Requirements: **no account** on the tablet (*Settings* → *Accounts*: remove
the Google or Samsung accounts first) and a single user.

### Turn it on

Tablet plugged in over USB: Padboard on the PC → *Connections* → *USB
devices* → **Turn on kiosk mode**. The row then reads *Kiosk mode on*. If
another app already manages the tablet, or it still has an account, the row
says so.

By hand, the same thing:

```sh
adb shell dpm set-device-owner io.github.hugoambiehl.padboard/.kiosk.KioskAdmin
adb shell am start -n io.github.hugoambiehl.padboard/.MainActivity
```

On LineageOS 19+ (Android 12L), the taskbar stays drawn over apps locked on
screen; Padboard's button turns it off. By hand:
`adb shell content insert --uri content://lineagesettings/system --bind name:s:enable_taskbar --bind value:s:0`
(`value:s:1` brings it back).

### Turn it off

Either of these undoes every setting and gives up the device owner role:
the tablet becomes an ordinary tablet again, and Padboard can be
uninstalled.

- From the PC: *Connections* → *Connected tablets* → **Release the tablet**
  (click, then click again at least a second later: a double-click only
  arms the button).
- On the tablet, even without a PC: hold the **bottom-left corner** of the
  screen (right against both edges: the spot is small, about 6 mm) for
  5 seconds without moving, then confirm. Nothing is ever drawn there, so
  it cannot be held by accident while using a button.

The confirmation, *Leave kiosk mode?*, lists what changes. Its red
**Leave kiosk mode** button only works after 2 seconds; *Cancel*, a touch
outside the dialog, Back, or 30 seconds without an answer all keep kiosk
mode.

Up to 0.2.0-rc.1 the gesture was in the top-right corner, next to the
connection pill and the clock: it could be triggered by mistake while
pairing. A tablet still on 0.1.0 or 0.2.0-rc.1 keeps that corner until it
is updated.

**Who left kiosk mode** is recorded on both sides:

- the tablet's log (`adb logcat -s Kiosk`, kept only a short while):
  `leaving kiosk mode, asked by: hidden gesture on the tablet` or
  `… the PC (Libérer la tablette)`;
- the PC's log (`padboard.log` in Padboard's configuration folder, see the
  Windows or Linux guide; it starts over at each launch of Padboard, the
  previous launch's log being kept as `padboard.log.1`):
  `the tablet left kiosk mode by=Gesture` (or `by=Pc`) with `seconds_ago`.
  A tablet that left kiosk mode away from the PC tells it at its next
  connection, once. *Release the tablet* is logged too, when it is sent
  (`order to the tablet order=ExitKiosk`).

Updates (`adb install -r`) work in kiosk mode: the app comes back on screen
right after.

### If the app no longer starts

While it is the device owner, Padboard cannot be uninstalled. In this order:

1. Install a fixed version over it (`adb install -r …`): updates are allowed
   in kiosk mode.
2. If the app starts at all, use the corner gesture (or start it with
   `adb shell am start -n io.github.hugoambiehl.padboard/.MainActivity`,
   then the gesture).
3. Last resort: a **factory reset** from the recovery menu (this wipes the
   tablet). The key combination depends on the model (Samsung with a home
   button: hold *Volume up + Home + Power* from power off), then *Wipe data /
   factory reset*.

## Uninstall

Leave kiosk mode first if it is on, then uninstall Padboard like any app
(or `adb uninstall io.github.hugoambiehl.padboard`).
