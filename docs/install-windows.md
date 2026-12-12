# Install Padboard on Windows

Windows 10 or 11, 64-bit. You also need an Android tablet with the Padboard
app ([tablet guide](install-tablet.md)).

## 1. Install the desktop app

1. Download `Padboard_<version>_x64-setup.exe` from the
   [latest release](https://github.com/Hugoambiehl/Padboard/releases/latest).
2. Optional: check the download. In PowerShell,
   `Get-FileHash .\Padboard_<version>_x64-setup.exe` must print the SHA-256
   listed for that file in the release's `SHA256SUMS`.
3. Run the installer. It has **no code signing certificate** (none for
   now), so SmartScreen shows *Windows protected your PC*: click *More
   info* → *Run anyway*. This is expected for every version.
   It installs for your user only (no administrator rights) and adds a Start
   menu entry. WebView2 comes with Windows 11; on Windows 10 the installer
   downloads it if it is missing.

The installer speaks English or French, following the language of Windows;
so does the app.

Padboard lives in the **notification area** (the icons next to the clock,
maybe under the `^` arrow): closing the window keeps it running for the
tablet. Use the icon to open the editor again or to quit. To start it with
Windows: *Connections* (the tablet pill at the top right) → *Startup* →
*Start Padboard when I sign in*.

## 2. Connect the tablet over USB

USB needs no pairing and no network: the cable is enough.

USB is optional: over Wi-Fi (section 3) you need nothing else.

1. **adb** carries the connection over the cable. It is part of Google's
   *Platform-Tools*, which are **not free software** (Android SDK License
   Agreement: no redistribution, use granted "to develop applications"),
   so Padboard does not include them. Two ways to get it:
   - **From Padboard**: *Connections* → *USB devices* → **Install adb…**.
     The dialog sums up Google's license and links to it; once you accept
     it, Padboard downloads a fixed version from Google (about 8 MB),
     checks its SHA-256 and the *Google LLC* signature of every program,
     and puts it in `%LOCALAPPDATA%\io.github.hugoambiehl.padboard\platform-tools\`.
     If Google republished that version's archive (it happened to 37.0.3),
     Padboard 0.4 and later accept the new file when Google's own index
     lists it with the same size and SHA-1, still require Google's
     signatures, and say so in orange under the path.
     *Remove adb* deletes it, after stopping its adb server, only if that
     server was started from this copy: another program's adb server
     (Touch Portal, Android Studio…) keeps running. The card shows the
     version of this copy; when a newer Padboard downloads a newer one,
     **Update adb…** (from 0.7.1) downloads and checks it first, then
     replaces the copy the same way (a failed download keeps the current
     one). If Google no longer
     offers that version,
     Padboard says so: use the other way.
   - **By yourself**: `winget install Google.PlatformTools` (or the zip from
     [Google's page](https://developer.android.com/tools/releases/platform-tools)),
     then sign out and back in so Padboard finds `adb` in the `PATH`, or
     point Padboard to `adb.exe` (*Choose the adb location…*). An `adb`
     in the `PATH` is used before the one Padboard downloaded.
2. On the tablet, turn on **USB debugging** (see the
   [tablet guide](install-tablet.md#usb-debugging)).
3. Plug the tablet in. If Windows already has a suitable driver, nothing
   is needed; otherwise see
   [If adb does not see the tablet](#if-adb-does-not-see-the-tablet).
4. Accept the *Allow USB debugging?* prompt on the tablet.
5. *Connections* → *USB devices* reads *Ready: port 47321 redirected* and the
   tablet connects by itself.

## 3. Or connect it over Wi-Fi

1. The Windows network must be **Private**: *Settings* → *Network &
   Internet* → *Wi-Fi* (or *Ethernet*) → your network → *Private network*.
   On a public network, Windows blocks the discovery of the PC.
2. In Padboard, click **Pair a device** → **Turn on Wi-Fi**. The first time,
   allow Padboard through the Windows firewall (*Private networks*).
3. On the tablet, pick your PC in the list (or type its address), then type
   the 6-digit code shown on the PC. **Check that both screens show the same
   fingerprint** (`XXXX-XXXX-XXXX`): if they differ, another device is
   pretending to be your PC, so cancel.
4. The tablet then reconnects by itself, and switches between USB and Wi-Fi
   without a gap when you plug or unplug the cable.

Wi-Fi uses TCP port 47322 (TLS) and mDNS (UDP 5353). Paired tablets are
listed in *Connections* → *Paired devices*, where you can revoke them.

## 4. Set up OBS Studio (optional)

In OBS 28 or later: *Tools* → *WebSocket Server Settings* → *Enable
WebSocket server*, then copy the port and the password into Padboard:
*Connections* → *OBS Studio* → *Control OBS*.

## If adb does not see the tablet

Plugged in with USB debugging on, the tablet should appear in *USB
devices* (and in `adb devices`). Whether Windows needs a driver for that
depends on the PC: it may already have one (from Windows Update, or
installed by another program; the PC Padboard was tested on had
Samsung's). If nothing shows up:

1. Try another cable (some only charge) and another USB port, and unlock
   the tablet: the *Allow USB debugging?* prompt only shows on an unlocked
   screen.
2. On the tablet, *Settings* → *System* → *Developer options*: *Revoke USB
   debugging authorizations*, then plug it in again and accept the prompt.
3. **As a last resort**, install the maker's driver. For Samsung: the
   *Samsung Android USB Driver for Windows*
   ([developer.samsung.com](https://developer.samsung.com/android-usb-driver)),
   then unplug and plug the tablet again. Other makers: see Google's
   [list of OEM USB drivers](https://developer.android.com/studio/run/oem-usb).
   In the Device Manager, the tablet should then appear as an *ADB
   Interface* rather than an unknown device.

## Several adb on the same PC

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
  location…* and pick the same `adb` as your other tools (for Android Studio: `%LOCALAPPDATA%\Android\Sdk\platform-tools\adb.exe`), or
  update them all to the same version.
- If two tools start the server at the same moment, one of the two adb
  processes stops with an error (harmless); the other server works, nothing
  else is needed. Padboard waits a second before starting the server
  itself, to make this rarer.

## Updates

Padboard looks for a new version at launch and once a day (*Connections* →
*About* → *Updates*; only the list of releases is asked from GitHub). If
the network is not ready yet (just after the PC starts), it tries again
after 5 minutes, then 30 minutes, without showing an error.

When a version is available, **Download** fetches its installer, checks
it (signed by the maintainer for this version, and listed in the release's
signed `SHA256SUMS`), saves it in your **Downloads** folder and opens the
Explorer on it. Then:

1. quit Padboard with **Quit Padboard** (closing the window only hides it
   near the clock);
2. run the selected file, `Padboard_<version>_x64-setup.exe`, and follow
   its steps as for the first install. Your configuration is kept.

If the installer offers to uninstall the previous version and that
step shows **Delete the application data** (*Supprimer les données de
l'application*), leave it **unticked**: ticked, it erases your
configuration (the PC's identity, its Wi-Fi key, the paired tablets, the
profiles). Installers from 0.2.0-rc.4 on uninstall the previous version
as an update and no longer show it; an older installer still does.

Padboard does not start the installer itself: it has no code signing
certificate (none for now), and started by Padboard an unsigned installer
looks suspicious to some antivirus programs (see below). If you do not
run it, Padboard offers the same file again at its next launch.

## If your antivirus blocks Padboard

The installer has no code signing certificate (the free one for open
source projects was declined for now), so an antivirus may take it for a
threat. Each installer is submitted to Bitdefender as a false positive
before it is published, but a new version can still be flagged. With **Bitdefender**, seen on
0.2.0-rc.2: started by Padboard, the installer was stopped by *Advanced
Threat Control* (`Atc4.Detection`), and Padboard itself was quarantined.
The same installer run by hand installed fine. Padboard no longer starts
it (see *Updates*), but if it happens:

- **The install fails** with *Error opening file for writing*
  (*Erreur lors de l'ouverture du fichier en écriture*) on
  `padboard-desktop.exe`, or **Padboard disappeared** (its shortcut no
  longer works):
  1. **restart the PC** (Bitdefender keeps blocking the installer until
     then, without a message);
  2. run the installer again (double-click). Your profiles and settings
     are kept.
- **Still blocked after a restart** (last resort): check the file first
  (below), then add a **temporary** Bitdefender exception for the
  installer file only, run it, and **remove the exception** right after.
  Never add an exception for a file whose SHA-256 is wrong.
- **Padboard no longer finds updates, or no longer starts with
  Windows**: after such a detection, Bitdefender silently adds firewall
  rules that block `padboard-desktop.exe` (by its path: they survive a
  reinstall), so the update check fails (*error sending request* in
  `padboard.log`) with nothing shown; it may also remove Padboard's start
  with the session. In Bitdefender: *Protection* → *Firewall* →
  *Rules*, delete the rules for Padboard (`padboard-desktop.exe`). Then
  in Padboard: *Connections* → *Startup*, turn *Start Padboard when I
  sign in* back on if it is off. (From 0.2.0-rc.4, once it is on,
  Padboard writes its start entry again by itself when it finds it gone;
  if you turned Padboard off in the Task Manager's *Startup apps*, it
  stays off.)
- **Check the file**: in PowerShell, `Get-FileHash` on the installer must
  print the SHA-256 listed in the release's `SHA256SUMS`. If it differs,
  delete the file and do not run it.
- **Report the false positive** to Bitdefender with the installer and the
  name of the detection:
  [bitdefender.com/submit](https://www.bitdefender.com/submit), category
  *False Positive*; confirmed false alarms are usually fixed within hours.
  Other antivirus programs have similar forms. You can also
  [open an issue](https://github.com/Hugoambiehl/Padboard/issues) so the
  maintainer reports it too.

## Second screen

The *Second écran* button shows a screen of the PC on the tablet that
pressed it: an **extra screen** once the virtual screen is installed
(below), otherwise a mirror of the **main monitor**. Touch the picture to use the mouse: tap to click, hold for a right
click, drag, two fingers to scroll. Hold a volume key on the tablet, or
press *Arrêter* on the PC (window or notification area), to go back to
the buttons. The first time a device asks, Padboard's window asks you
first (its taskbar button flashes if it stays behind).

- Touches do not reach windows run as administrator (the same Windows
  rule as for keyboard shortcuts).
- Windows N editions need the **Media Feature Pack** (*Settings* →
  *Apps* → *Optional features*) for the video encoder: without it the
  button is greyed out in the library and says so.

## The extended screen

To use the tablet as an **extra screen** (windows can be moved onto
it), Padboard needs a virtual monitor: *Connexions* → *Écran étendu* →
*Installer l'écran virtuel…*. It is
[Virtual Display Driver](https://github.com/VirtualDrivers/Virtual-Display-Driver),
a separate free project (MIT, parts MS-PL), not made by Padboard and
never shipped with it: Padboard downloads its official signed release,
checks its fingerprint and its signatures (SignPath Foundation), then
installs it after **one administrator prompt**. Windows then asks in
its own **« Sécurité de Windows »** window whether to install this
device software (publisher: SignPath Foundation): click **Installer**;
« Toujours faire confiance » can stay unchecked. A monitor may go black
for a moment during the install: Windows turns the new virtual monitor
on, Padboard turns it off and puts your monitors back as they were
(resolution, place, refresh rate). Cancelling either prompt leaves
nothing behind. Nothing else is installed: no service, no scheduled
task.

- At rest the virtual monitor is **off** (detached): Windows and your
  windows ignore it. Padboard turns it on (1728×1080, right of your
  monitors, or left: *Écran étendu* card) only while the tablet shows
  it, and off again when the second screen stops. Your monitors'
  resolution and refresh rate never change.
- If the virtual monitor is turned off on the PC during a second screen
  (Win+P, *Settings*), the tablet says so after a few seconds and shows
  the picture again as soon as it is back.
- A window left on the tablet's screen moves back to your monitor when
  it stops. With *Remember window locations based on monitor
  connection* (a Windows setting), Windows may put it back on the
  tablet's screen next time.
- **If the virtual screen stays active on the PC after Padboard closed**
  (Padboard was killed or crashed; windows seem to disappear, moved to
  it): **start Padboard again**, it turns it off at launch. Otherwise,
  the card's text says what fits your PC:
  - **one monitor**: Windows does not offer « Déconnecter cet écran »
    then. **Win+P** then **« Écran du PC uniquement »** (*PC screen
    only*), or *Paramètres* → *Système* → *Écran*, the displays menu,
    **« Afficher uniquement sur 1 »** (*Show only on 1*: your monitor's
    number, not the virtual screen's), then *Conserver les
    modifications*;
  - **several monitors**: *Paramètres* → *Système* → *Écran*, select
    the virtual screen, then **« Déconnecter cet écran »** (*Disconnect
    this display*). Win+P « Écran du PC uniquement » would turn your
    other monitors off as well (« Étendre » brings them back, with the
    virtual screen).
- VDD has its own control channel, open to every account of the PC
  ([SECURITY.md](../SECURITY.md)). Remove it with *Retirer l'écran
  virtuel* (one administrator prompt): the device, its driver, its
  greyed-out monitors in Device Manager and `C:\VirtualDisplayDriver`
  go. Uninstalling Padboard offers to remove
  it too (checked by default).
- Without it, the second screen stays a mirror of the main monitor.

## The virtual game controller

The *Bouton de manette* action presses a button of a virtual **Xbox 360
controller**, for games that ignore the keyboard. On Windows it needs a
driver: *Connexions* → *Manette virtuelle* → *Installer le pilote de
manette…*. It is [ViGEmBus](https://github.com/nefarius/ViGEmBus) 1.22.0,
a separate free project (BSD-3-Clause), not made by Padboard and never
shipped with it. Its author **archived it in November 2023**: it gets no
more updates, but it still installs and works on Windows 11 with
*Memory integrity* on (checked on the test PC, no restart). Padboard
downloads its official installer, checks its fingerprint and its
signature (Nefarius Software Solutions e.U.; the certificate has expired
since, the signature being timestamped stays valid), then installs it
after **one administrator prompt**, without any other window.

- Until the driver is there, *Bouton de manette* is greyed out in the
  library, with the reason.
- The controller appears only from the first press, and goes when
  Padboard quits (even if it crashes).
- **Already installed by another program** (Sunshine, DS4Windows…):
  Padboard uses it as it is, and never removes it.
- The card follows the PC: a driver installed or removed by another
  program shows within a few seconds while *Connexions* is open.
- Remove it with *Retirer le pilote de manette* (one administrator
  prompt), offered only if Padboard installed it. If Windows still holds
  the driver, it finishes removing it at the **next restart**: the card
  says so, *Bouton de manette* is greyed out and refused until then
  (« redémarre le PC pour finir le retrait »), and installing it again
  waits for that restart.
- Uninstalling Padboard offers to remove it too, only if Padboard
  installed it (see [Uninstall](#uninstall)); otherwise *Settings* →
  *Apps* → *Installed apps* → *ViGEm Bus Driver*.

## Good to know

- Keyboard shortcuts do not reach windows run as administrator (a Windows
  rule, UIPI).
- The log of the last launch is `padboard.log` in
  `%APPDATA%\io.github.hugoambiehl.padboard\`, with the configuration;
  the launch before it is in `padboard.log.1`.
- **Shared PCs**: only the adb server may connect to the USB port, but
  adb itself accepts commands from any local account: on a PC used by
  several accounts at the same time, another account could reach the
  tablet, and through it Padboard, while it runs ([SECURITY.md](../SECURITY.md)).

## Uninstall

Quit Padboard (notification area icon → *Quit Padboard*), then *Settings* →
*Apps* → *Installed apps* → *Padboard* → *Uninstall*. Tick *Delete the
application data* to remove your configuration too
(`%APPDATA%\io.github.hugoambiehl.padboard\`); otherwise it stays for a
later install. Turn *Startup* off first if you enabled it. If Padboard
installed the virtual screen, the uninstaller offers *Retirer aussi
l'écran virtuel* (checked by default, one administrator prompt); if
Padboard installed the game controller driver, *Retirer aussi le pilote
de manette (ViGEmBus)* likewise (never one another program installed).
An update never removes either.

After uninstalling, Windows may keep a `Padboard` value under
`HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run`.
It is Windows's own record of the *Startup apps* switch (Task Manager,
*Settings*), never written by Padboard, and it does nothing without
Padboard's `Run` entry, which the uninstaller removes: you can leave it.
