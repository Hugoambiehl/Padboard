# Changelog

Notable changes of Padboard, generated from the commit history with
[git-cliff](https://git-cliff.org). Versions follow [Semantic Versioning](https://semver.org).

## 0.7.0 (2026-12-12)

**Game controller.** A button can press a button of a virtual Xbox 360 controller, once or for as long as the finger is down. Linux: nothing to install. Windows: through ViGEmBus (a separate open source project, no longer maintained), downloaded on request and installed once with one administrator prompt; the uninstaller can remove it too. A ViGEmBus installed by another program is used, never removed.

**Euro Truck Simulator 2 / American Truck Simulator.** Padboard installs its own module in the game from the *ETS2 / ATS* card (Steam libraries found by themselves, other folders can be added), and removes it. The pack drives the truck without any keyboard shortcut: indicators, lights, horns, wipers, cruise control, engine, parking brake… lit up with the truck's state, and shows the speed, the speed limit, the fuel and the navigation. The game takes its controls only while it is in front.

**Discord.** The Discord pack mutes your microphone and deafens Discord through Discord's local API, with your own Discord application (the *Discord* card guides you; Discord asks once), lit up with Discord's state. No keyboard shortcut.

**F1 25.** Padboard reads the game's UDP telemetry (off by default; formats 2025 and 2026, broadcast optional): the F1 25 pack shows the position, the lap, the fuel in laps, DRS, flags, safety car and VSC, greyed out a few seconds after the game stops sending. Padboard can relay the telemetry to other programs, and never shares a port another program listens on; with Project Aeternum, its own relay is recommended (the *F1 25* card says how).

Update the PC first, then the tablet from the PC.

### Features

- **actions**: Add a virtual game controller button on Linux
- **trucks**: Add the ETS2 / ATS game module
- **trucks**: Connect to the game module and set it up from the PC
- **packs**: Drive the truck through the game module
- **actions**: Drive a virtual Xbox 360 pad through ViGEmBus on Windows
- **desktop**: Install and remove ViGEmBus on request on Windows
- **editor**: Offer the game controller driver and grey out the pad without it
- **about**: Link downloaded drivers to their project page
- **installer**: Offer to remove ViGEmBus when uninstalling Padboard
- **discord**: Drive Discord's microphone and sound through its local API
- **f1**: Show F1 25's race from its telemetry and relay it to other programs

### Fixes

- **packs**: Give an imported profile or page a free name
- **tablet**: Release a held button when the pager takes the swipe over
- **installer**: Make no desktop shortcut in an update without one

## 0.6.0 (2026-12-04)

**Button gestures.** A button can run another action when it is held (half a second) or tapped twice. A keyboard shortcut can also stay down for as long as the button is held: push to talk, a horn in a game.

**HTTP requests and commands.** A button can send an HTTP request (Home Assistant, a webhook…); a secret header (a token) is kept apart from the profiles and never shown again. A button can also run a program with its arguments, without a shell, only once it is approved on the PC; any change asks again.

**Applications.** *Lancer une application* lists the installed applications by name, with their icons. On Windows, a button can bring an application that already runs to the front instead of starting it again.

**Profiles that follow the application in front.** Link applications to a profile: the tablet shows it when one of them comes to the front, keeps it while you switch to other windows, and goes back when the application closes. A profile shown by hand stays until the application in front changes. Windows and Linux on X11; on Wayland, where no application may know which window is in front, the profile shows while its application runs.

**Packs.** Ready-made profiles and pages: Padboard comes with packs for Euro Truck Simulator 2 / American Truck Simulator, Discord, OBS and Project Aeternum, and any profile or page can be exported to a file and imported on another PC. Before an import, Padboard lists every command, web address and program the pack holds; the programs it starts wait for approval on the PC, as commands do. A pack never holds a secret.

**OBS.** A button can show or hide a source in a scene, and shows whether it is visible.

**Newer versions.** A button made by a newer version of Padboard (a profile from another PC, or after going back to an older version) stays greyed out on its own, instead of setting the whole configuration aside.

Update the PC first, then the tablet from the PC.

### Features

- **config**: Keep actions from a newer version on their own buttons
- **editor**: Explain actions from a newer version of Padboard
- **actions**: Add the OBS source visibility command
- **obs**: Show or hide a source and follow its visibility
- **editor**: Pick the scene, source and mode of an OBS source button
- **actions**: Hold a hotkey's keys down and let them go
- **config**: Long press and double tap actions on buttons
- **server**: Tell long presses, double taps and held keys apart
- **editor**: Set a button's hold mode, long press and double tap
- **actions**: Add the HTTP request and command actions
- **server**: Send HTTP requests and run approved commands
- **editor**: Set up HTTP requests and commands, approve commands
- **actions**: List installed applications, bring a running one forward
- **editor**: Pick an installed application by name
- **actions**: Know the application in front and the running programs
- **profiles**: Show a profile while its application is in front
- **editor**: Link applications to a profile
- **packs**: Hold programs opened by a pack until approved on the PC
- **packs**: Export and import profiles and pages as pack files
- **editor**: Import and export packs
- **packs**: Give the Project Aeternum pack its real shortcuts

### Fixes

- **editor**: Say the OBS mute action mutes an input's sound
- **http**: Show the status a failed request answered
- **profiles**: List only programs with a window, with a search
- **editor**: Keep the page from scrolling as a whole
- **packs**: Offer F1 25 as Aeternum's linked game, unticked
- **profiles**: See a Store app close by its own process
- **editor**: Keep the page tabs, + and grid size on one line
- **profiles**: Leave Padboard and Windows' shell out of running programs
- **packs**: Shorten Aeternum's Pause Hotkeys subtitle to fit a tile

## 0.5.0 (2026-12-02)

**Second screen.** A *Second écran* button shows the PC on the tablet, over USB or Wi-Fi (on Wi-Fi the picture's bitrate follows the network). Linux (GNOME; other desktops with screen sharing should work, mirror only where no virtual screen is available): an extra screen. Windows: an extra screen too, through Virtual Display Driver (a separate open source project, MIT and MS-PL), downloaded on request and installed once, with one administrator prompt; it is off at rest and on only while the tablet shows it. If it ever stays on after Padboard closed, start Padboard again, or use *Settings* → *System* → *Display* → *Disconnect this display* (with one monitor: Win+P → *PC screen only*); Padboard says which. Without it, the main monitor is mirrored. If the virtual screen is turned off on the PC, or made a copy of a monitor (Win+P), the tablet says so over the picture. The picture is captured and encoded on the graphics card, at 60 frames a second at most. The uninstaller can remove the virtual screen too. Touch the picture to use the mouse: tap to click, hold for a right click, drag, scroll with two fingers. Hold a volume key to go back to the buttons, or press *Arrêter* on the PC. The PC asks before a device shows its screen for the first time, and remembers the answer only for a paired or USB-checked connection; when it is refused on the PC, the tablet says so. Where it cannot run (no encoder, Windows N without the Media Feature Pack), the library shows it greyed out with what to do.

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
- **desktop**: Install, remove, attach and detach the virtual display driver
- **desktop**: Capture VDD's monitor for the extended screen
- **desktop**: Offer the virtual screen in the connections view
- **installer**: Offer to remove the virtual screen when uninstalling
- **android**: Say over the second screen when the PC's screen is gone
- **desktop**: Tell the tablet when the virtual screen is turned off

### Fixes

- **desktop**: Remove the downloaded adb even while a command runs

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

