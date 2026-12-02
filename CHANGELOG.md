# Changelog

Notable changes of Padboard, generated from the commit history with
[git-cliff](https://git-cliff.org). Versions follow [Semantic Versioning](https://semver.org).

## 0.5.0-rc.3 (2026-12-02)

**Second screen.** A *Second écran* button shows the PC on the tablet, over USB or Wi-Fi (on Wi-Fi the picture's bitrate follows the network). Linux (GNOME; other desktops with screen sharing should work, mirror only where no virtual screen is available): an extra screen. Windows: an extra screen too, through Virtual Display Driver (a separate open source project, MIT and MS-PL), downloaded on request and installed once, with one administrator prompt; it is off at rest and on only while the tablet shows it. If it ever stays on after Padboard closed, start Padboard again, or use *Settings* → *System* → *Display* → *Disconnect this display* (with one monitor: Win+P → *PC screen only*); the card says which. Without it, the main monitor is mirrored. The picture is captured and encoded on the graphics card, at 60 frames a second at most. The uninstaller can remove the virtual screen too. Touch the picture to use the mouse: tap to click, hold for a right click, drag, scroll with two fingers. Hold a volume key to go back to the buttons, or press *Arrêter* on the PC. The PC asks before a device shows its screen for the first time, and remembers the answer only for a paired or USB-checked connection; when it is refused on the PC, the tablet says so. Where it cannot run (no encoder, Windows N without the Media Feature Pack), the library shows it greyed out with what to do.

**Open.** The *Ouvrir* action now says what it opens (application, file, folder, website), and the library has *Lancer une application*, *Ouvrir un fichier ou un dossier* and *Ouvrir un site web*.

**USB.** Only the adb server may connect to the USB port now; another program is refused, and the USB card says which one.

**Windows.** *Supprimer adb* works while adb is busy.

Update the PC first, then the tablet from the PC.

### Features

- **desktop**: Accept USB connections only from the adb server
- **android**: Say when the PC refuses the USB connection
- **editor**: Clear library entries for the open action
- Second écran action, with its stop on the PC
- **desktop**: Share a virtual Linux screen through the ScreenCast portal
- **android**: Show the PC's second screen
- **desktop**: Ask on the PC before a device's first second screen
- **desktop**: Ask about a second screen in a desktop notification
- **desktop**: Turn the tablet's touches into mouse gestures
- **desktop**: Move the PC's pointer from the tablet on Linux
- **android**: Send the second screen's touches to the PC
- **desktop**: Capture the Windows screen for the tablet
- **desktop**: Mirror a monitor where Linux cannot add a screen
- **desktop**: Offer the second screen by default, greyed out when it cannot run
- **desktop**: Capture the Windows screen through the GPU and survive a lock
- **desktop**: Offer the automatic adb search back once a location is chosen
- **desktop**: Draw the Windows pointer with its real shape
- **desktop**: Adapt the second screen's bitrate over Wi-Fi
- **protocol**: Add a reason for a second screen refused on the PC
- **desktop**: Install, remove, attach and detach the virtual display driver
- **desktop**: Capture VDD's monitor for the extended screen
- **desktop**: Offer the virtual screen in the connections view
- **installer**: Offer to remove the virtual screen when uninstalling
- **protocol**: Add a notice to the second screen's stream
- **android**: Say over the second screen when the PC's screen is gone
- **desktop**: Tell the tablet when the virtual screen is turned off

### Fixes

- **desktop**: Remove the downloaded adb even while a command runs
- **screen**: Tell the tablet that the PC refused the second screen
- **screen**: Stop logging the encoder's output cut by a stop as a failure
- **desktop**: Put the physical monitors back after Windows changed one
- **desktop**: Undo a failed virtual screen install, clean its removal
- **desktop**: Give the virtual screen's real rescue, open help links directly
- **desktop**: Cap the Windows capture at the stream's frame rate
- **installer**: Show the virtual screen checkbox when uninstalling
- **screen**: Find VDD's monitor by its device path at every attempt
- **vdd**: Fit the rescue text to the number of monitors

## 0.4.0 (2026-11-27)

### Features

- **desktop**: Accept a republished Platform-Tools archive from Google's index

### Fixes

- **android**: Stay in front after leaving kiosk mode on Android 7
- **android**: Back off when another session of the tablet takes the PC
- **android**: Keep one screen and one connection in kiosk mode
- **desktop**: Log a tablet superseding itself, redraw only what changed
- **android**: Keep a home entry's screen alive until it hands over
- **android**: Ask for the local network only when Wi-Fi is wanted

## 0.3.0 (2026-11-26)

### Features

- **android**: Run on Android 7.0 (minSdk 24)

### Fixes

- **desktop**: Read a tablet's device owner on Android 7.0
- **desktop**: Don't blame another program for a missing autostart entry
- **desktop**: Close OBS connections cleanly instead of dropping them
- **android**: Resolve portal-only plugins from the Gradle Plugin Portal only

## 0.2.2 (2026-11-26)

### Fixes

- **desktop**: Explain refused Platform-Tools downloads
- **desktop**: Pin the republished Platform-Tools 37.0.3 archive
- **deps**: Update cookie and url for RUSTSEC-2026-0594 and RUSTSEC-2026-0592
- **release**: Find the APK signing properties in their default place

## 0.2.1 (2026-11-19)

### Features

- **release**: Show SecureAge under its VirusTotal site name in verify-release
- **desktop**: Keep the previous launch's log as padboard.log.1

### Fixes

- **obs**: Refresh the editor's scene and input lists when OBS sends them
- **installer**: Skip the directory page when Padboard is installed
- **installer**: Correct the French texts of the installer
- **release**: Version release candidates' .deb with a tilde
- **obs**: Ask OBS nothing until it has finished starting

## 0.2.0 (2026-11-17)

### Upgrading from 0.1.0

0.1.0 cannot update itself: install this version by hand once. On Windows, run the new installer over the old version (your configuration is kept); on Linux, `sudo apt install ./Padboard_<version>_amd64.deb`. Then plug the tablet in over USB and click **Update** next to it in the PC's connections view (USB devices card). From then on, the PC looks for new versions by itself and updates the tablet.

### Features

- **desktop**: Look for new versions; on Windows, download the installer, check it and show it
- **protocol**: Protocol 5 with a frozen core and update-only sessions
- **desktop**: Update USB tablets to the PC's version
- Update kiosk tablets over Wi-Fi from the PC
- **android**: Say when the paired PC is visible but unreachable
- **desktop**: Say when a tablet's Wi-Fi session keeps dropping
- **desktop**: Say when an update did not install
- **desktop**: Offer to download Google's adb on Windows
- **desktop**: Detect another adb's server and a server that keeps stopping
- **kiosk**: Report who took the tablet out of kiosk mode

### Fixes

- **desktop**: Keep the session autostart entry per user
- Never print a secret through Debug or toString
- **linux**: Make the .deb depend on ca-certificates
- **kiosk**: The exit gesture moves to the bottom-left corner, with a clearer confirmation
- **desktop**: A double-click no longer releases a tablet from kiosk mode
- **windows**: Keep the configuration and autostart across updates

## 0.1.0 (2026-11-12)

Initial release.

- **Desktop app** (Windows 10/11, Linux): an editor for the tablet's buttons, with pages, folders, profiles, drag and drop, undo and redo, Lucide icons and colors. It lives in the notification area and can start with the session.
- **Actions**: keyboard shortcuts, media controls, volume and sound output mute, microphone mute, opening an app, a file or a website, locking the session, multi actions, page and folder navigation, and OBS Studio (scenes, recording, streaming, audio inputs). Buttons show live states: microphone muted, active scene, REC, LIVE.
- **Tablet app** (Android 8+): the button grid with page swipes and folders, over USB (no setup) or Wi-Fi (TLS, PIN pairing with a key fingerprint check), automatic reconnection and USB/Wi-Fi switch, kiosk mode for a dedicated tablet, screensaver with a clock.
- English and French.

