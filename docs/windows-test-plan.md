# Windows test plan

Manual checks of a Windows build before a release: install it, connect the
tablet over USB and Wi-Fi, and try every action. The user guide is
[install-windows.md](install-windows.md).

**Test area**: keys and text sent by the tablet go to a new, untitled
Notepad (« Sans titre »), closed without saving. Never use a system
file (`win.ini`, `system.ini`, anything under `C:\Windows`) as the test
area, even one a check opened: a stray key would change it.

## 1. Get the app

### A. Installer of a release (or release candidate)

Download `Padboard_<version>_x64-setup.exe` from the GitHub release (a draft
release is visible to the maintainers only), or
`gh release download v0.1.0-rc.1 -p '*-setup.exe'`, then run it as in step 3
below. Check it against `SHA256SUMS` (`Get-FileHash <file>` in PowerShell).

### B. Installer built by the CI (no tools on the PC)

1. GitHub → *Actions* → *CI* → *Run workflow* → tick **Also build the Windows
   installer** → *Run workflow* (or `gh workflow run CI -f installer=true` with
   a token allowed to run workflows).
2. When the run is green, download the **padboard-windows-installer**
   artifact (a zip holding `Padboard_<version>_x64-setup.exe`; kept 14 days).
3. Run the installer. It is unsigned: SmartScreen shows *Windows protected
   your PC* → *More info* → *Run anyway*. It installs for the current user
   (no admin rights) and adds a Start menu entry. WebView2 is part of
   Windows 11; on Windows 10 the installer fetches it if missing.

### C. Build on the PC

Tools: Git, Node.js 24, Rust (`rustup`, default MSVC toolchain), and Visual
Studio Build Tools 2022 with *Desktop development with C++* (MSVC and the
Windows SDK; free to use, not open source).

```powershell
git clone <repo> padboard
cd padboard\apps\desktop
npm ci
npx tauri build --bundles nsis    # installer: ..\..\target\release\bundle\nsis\
npm run tauri dev                 # or run it in development mode
```

Configuration and the log of the last launch (`padboard.log`; the one
before in `padboard.log.1`, from 0.2.1-rc.2) live in
`%APPDATA%\io.github.hugoambiehl.padboard\`. Padboard keeps the log open
for writing while it runs, so `[IO.File]::ReadAllBytes` (which does not
share writing) fails on it then; read it with shared access:

```powershell
$log = "$env:APPDATA\io.github.hugoambiehl.padboard\padboard.log"
$s = [IO.File]::Open($log, 'Open', 'Read', 'ReadWrite')
$r = New-Object IO.StreamReader($s); $r.ReadToEnd(); $r.Close()
```

## 2. Tablet over USB

1. Get adb: either *Installer adb…* (next table, from 0.2), or
   `winget install Google.PlatformTools` then sign out and back in so
   Padboard sees it in `PATH`, or point Padboard to `adb.exe` (*Connexions*
   → *Appareils USB* → *Choisir l'emplacement d'adb…*). Google's
   Platform-Tools are not free software (Android SDK license).
2. Plug the tablet. Windows may already have a driver for it (Windows
   Update, or installed by another program); Samsung's *Android USB Driver
   for Windows* only if `adb devices` lists nothing (`docs/install-windows.md`, *If adb does not see the tablet*).
3. Accept the *Allow USB debugging* prompt on the tablet (new PC = new key).
4. *Connexions* → *Appareils USB* should say *Prête : port 47321 redirigé*,
   and the tablet connects by itself (pill: *USB*).

### Installer adb (from 0.2)

The button shows only while no adb is found: first remove the winget copy
(`winget uninstall Google.PlatformTools`, then sign out and back in), or
use another Windows account. Normal mode (not test mode: adb is off there).

| Check | Do | Expect |
|---|---|---|
| Offered | *Connexions* → *Appareils USB* | *adb est introuvable. Il ne sert qu'à la connexion USB : le Wi-Fi fonctionne sans.*, the offer text and **Installer adb…** |
| Honest dialog | **Installer adb…** | Says optional; §3.1 and §3.4 summed up; *Padboard n'est pas affilié à Google*; *Lire la licence complète* opens developer.android.com/studio/terms; **Télécharger et installer** disabled until the box is ticked |
| Install | Tick, **Télécharger et installer** | Within seconds: the card shows `…\AppData\Local\io.github.hugoambiehl.padboard\platform-tools\adb.exe` and *Platform-Tools 37.0.3 de Google, téléchargés par Padboard.*; the tablet connects over USB; `padboard.log` holds *the user accepted the Android SDK license* and *platform-tools installed* |
| Signatures | In PowerShell: `Get-AuthenticodeSignature "$env:LOCALAPPDATA\io.github.hugoambiehl.padboard\platform-tools\*.exe"` | *Valid*, signer *CN=Google LLC* for each |
| PATH first | `winget install Google.PlatformTools`, sign out and in, start Padboard | The card shows the winget `adb.exe` (an `adb` in `PATH` wins) |
| Remove | Back to the downloaded copy (uninstall winget's), **Supprimer adb** | The folder is gone, the offer is back, the USB connection stops; no error; `padboard.log`: *our adb server stopped* |
| Remove, another program's server | Install again; stop the server (`…\platform-tools\adb.exe kill-server`), start another adb's (Touch Portal's, or any adb in another folder: `<that adb> start-server`), wait for the card to be ready, **Supprimer adb** | The folder is gone; the other server still runs: `<that adb> devices` answers at once, without *daemon started*; `padboard.log`: *adb server started by another program: left running* with its path (from 0.2.0-rc.2; rc.1 stopped it) |
| Licences | *À propos* → *Licences* | *Téléchargé à la demande, non inclus dans Padboard: Android SDK Platform-Tools 37.0.3 · Google LLC* |
| Pinned archive (from 0.4) | After *Install* | No orange line under the path; `padboard.log` has no *accepted from Google's index*; no `padboard-from-index.json` in the folder |

A republished archive accepted from Google's index (#18, from 0.4) cannot
be produced on demand: the unit tests of `platform_tools` cover it (index
read, same version / file name / size / SHA-1 required, signatures still
checked). If it ever happens for real: orange line *Archive republiée par
Google…* under the path, `padboard.log` at WARN *NOT the pinned archive,
accepted from Google's index* with both SHA-256s and the SHA-1, and
`padboard-from-index.json` next to `adb.exe`; then pin the new archive
(`scripts/platform-tools-pin.sh`) in the next release.

## 3. Tablet over Wi-Fi

1. The Windows network must be **Private** (*Settings → Network → Wi-Fi →
   your network → Private*), or mDNS discovery is blocked.
2. In Padboard, turn on Wi-Fi (*Connexions* toggle, or *Associer un appareil*
   → *Activer le Wi-Fi*). On the firewall prompt, allow Padboard on **private
   networks** (TCP 47322 and mDNS, UDP 5353).
3. The tablet pairs with one PC: on the tablet, open the connection pill →
   *Oublier ce PC* (it then has to pair again with the Linux PC later).
4. Unplug the cable (or remove the reverse: `adb reverse --remove-all`). The
   tablet lists the Windows PC: choose it, check that the fingerprint shown
   on both sides is the same, type the PIN shown by *Associer un appareil*.
5. The pill says *Wi-Fi*. Plug the cable back: it switches to USB without a
   break.

## 4. Test every action

Use a profile made for the test (or the demo one). For safe experiments,
`$env:PADBOARD_TEST_DIR="C:\Temp\padboard-test"` before starting Padboard from
PowerShell gives a separate configuration whose actions are only recorded
(add `$env:PADBOARD_TEST_SYSTEM="1"` to run them for real); its log is
`app.log` in that folder.

| Action | Do | Expect |
|---|---|---|
| Shortcut | The demo *Explorateur* (Win + E); record Ctrl + Shift + Esc in the inspector | Explorer opens; Task Manager opens. Keys do not reach windows run as administrator (Windows UIPI) |
| Media | Play something in Spotify or YouTube in Edge/Firefox; *Lecture / Pause*, *Suivant*, *Précédent*, *Stop* | The player obeys; the tile shows the pause icon while playing (within a second); with no player, the media key is sent |
| Volume | *Volume +* / *−* (5 %), *Régler à 30 %*, *Muet* | Same value as the Windows volume slider; muted: red *Coupé* tile; change it from Windows: the tablet follows within half a second |
| Microphone | *Micro* on the default **recording** device | Mutes / unmutes (*Settings → Sound → Input*); red tile while muted, also when muted from Windows; no microphone: dimmed tile |
| Open | `https://example.org`, the library's *Documents* button (`shell:Personal`, works with redirected Documents), `%USERPROFILE%\Desktop`, a `.txt` file, `notepad.exe`, a Start menu `.lnk` | Each opens with its default handler |
| Lock | *Verrouiller* | The session locks (as Win + L) |
| Navigation | Next / previous page, folder, back | As on Linux |
| Multi action | Micro, pause 500 ms, volume +, next page | Steps in order; pressing again while it runs does nothing |
| OBS | OBS Studio 28+: *Tools → WebSocket Server Settings* → enable, copy port and password into *Connexions → OBS* | Status *Connecté*; scene buttons (active scene highlighted), *Enregistrer* (REC badge), *Live* with a real service (EN DIRECT badge), source mute (red); OBS closed: OBS tiles dimmed, back by themselves when it reopens |

Also check: the tablet shows the right states right after connecting, after
a cable unplug/replug, and after the PC wakes from sleep.

## 5. Notification area and startup

| Check | Do | Expect |
|---|---|---|
| Tray icon | Start Padboard | The Padboard icon is in the notification area (maybe under the `^` overflow); its tooltip and menu show the connected tablet (*Galaxy Tab A · USB*) or *Aucune tablette connectée*; *Settings → Personalization → Taskbar → Other system tray icons* names it *Padboard* |
| Tray menu | Left click the icon; right click → *Ouvrir Padboard* / *Quitter Padboard* | Left click and *Ouvrir* show the window; *Quitter* closes Padboard (the tablet loses the PC) |
| First close | Close the window (X) for the first time | A dialog explains Padboard stays in the notification area: *Réduire…* hides the window, the tablet keeps working; *Quitter* quits |
| Next closes | Close the window again | It hides at once, no dialog |
| Second launch | Start Padboard from the Start menu while it runs hidden | The running window comes back (no second Padboard); `%APPDATA%\io.github.hugoambiehl.padboard\padboard.log` keeps the running instance's lines and gains *launched again: showing the window* |
| Startup | *Connexions* → *Démarrage* → turn on, sign out and in | Padboard starts hidden in the notification area and the tablet connects; turned off: it does not start (*Task Manager → Startup apps* lists it while on). The `Padboard` value of `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` is `"<install dir>\padboard-desktop.exe" --hidden`, path in quotes |
| Installed apps | *Settings → Apps → Installed apps* | Padboard's publisher is *Hugo Ambiehl* |

## 6. In-app update (from 0.2)

Tests the real update (download, signature, installer shown in the
Explorer, install run by hand, restart) against
**local test releases**: nothing is published. Two test installers of
different versions are built with the `test-updates` feature (test builds
only: the release workflow refuses it) and served from this PC. They
replace the installed Padboard: note its version first and reinstall the
official one at the end. Everything runs in **test mode**
(`PADBOARD_TEST_DIR`): the real configuration in `%APPDATA%` is never used.

**Before**: quit the running Padboard (tray → *Quitter Padboard*).
Tools: those of 1.C, plus Git Bash with Python 3 (for
`scripts/test-releases.sh`).

### Build the two versions

In `apps\desktop` (PowerShell), on an up-to-date `main`:

```powershell
npm ci
# The versions as config files (JSON on the command line loses its quotes in PowerShell)
Set-Content $env:TEMP\v1.json '{"version":"0.2.0-rc.1"}'
Set-Content $env:TEMP\v2.json '{"version":"0.2.0-rc.2"}'
$common = '--bundles', 'nsis', '--features', 'test-updates', '--config', 'src-tauri/tauri.test-updates.conf.json'
npx tauri build @common --config $env:TEMP\v1.json
Copy-Item ..\..\target\release\bundle\nsis\Padboard_0.2.0-rc.1_x64-setup.exe $env:TEMP\A.exe
npx tauri build @common --config $env:TEMP\v2.json
Copy-Item ..\..\target\release\bundle\nsis\Padboard_0.2.0-rc.2_x64-setup.exe $env:TEMP\B.exe
```

### Serve version B (Git Bash, repository root; keep it open)

```bash
scripts/test-releases.sh add 0.2.0-rc.2 --installer "$TEMP/B.exe"
scripts/test-releases.sh serve      # http://127.0.0.1:8765, prints each request
```

### Install and start version A in test mode (PowerShell)

```powershell
& $env:TEMP\A.exe /S                       # silent: does not start the app
$env:PADBOARD_TEST_DIR = "$env:TEMP\padboard-update-test"
$env:PADBOARD_TEST_RELEASES = 'http://127.0.0.1:8765'
$env:PADBOARD_TEST_UPDATE_KEY = "$PWD\..\..\target\test-releases\test-update.key.pub"
$env:PADBOARD_TEST_APP_VERSION = '0.2.0-rc.1'
& "$env:LOCALAPPDATA\Padboard\padboard-desktop.exe"
```

(If Padboard is installed elsewhere, use the path of its Start menu
shortcut.) The window title must read **Padboard (mode test)**.

### Checks

| Check | Do | Expect |
|---|---|---|
| Found | *Connexions* → *À propos* → *Mises à jour*: turn on **Versions de test**, then *Rechercher* | *La version 0.2.0-rc.2 est disponible.*, the header shows *Mise à jour 0.2.0-rc.2*; the server window shows `GET /api/releases` |
| Shown, not started | Rename a button in the editor, then *Télécharger* | *La version 0.2.0-rc.2 est téléchargée et vérifiée.*, *Ferme Padboard, puis lance ce fichier :* and the path (test mode: `%TEMP%\padboard-update-test\config\downloads\Padboard_0.2.0-rc.2_x64-setup.exe`); the **Explorer opens with that file selected**; Padboard keeps running, **no installer starts by itself**; `app.log`: *installer downloaded and checked*, *the installer is not started by Padboard* |
| Show again | Close the Explorer, *Afficher le fichier* | The Explorer opens again on the file |
| Edits kept | *Quitter Padboard* (in the card), then double-click the file | The installer's **wizard**, **no UAC prompt**; follow it to the end and leave *Run Padboard* ticked: Padboard starts, title still *Padboard (mode test)* (else close it at once and note it), the renamed button is there; *Settings → Apps → Installed apps*: Padboard **0.2.0-rc.2** |
| Up to date | Restart version B with the same variables but `PADBOARD_TEST_APP_VERSION = '0.2.0-rc.2'`, *Rechercher* | *Padboard est à jour* (never an older or the same version) |
| Tampered installer | Reinstall A (`& $env:TEMP\A.exe /S`), delete the test dir's `config\downloads`, start A as above; in Git Bash append a byte to the served installer: `printf x >> target/test-releases/releases/download/v0.2.0-rc.2/Padboard_0.2.0-rc.2_x64-setup.exe`; *Rechercher*, *Télécharger* | *Le fichier téléchargé n’est pas signé pour cette version : mise à jour refusée.*, no file in `config\downloads`, no Explorer |
| Forged version | `scripts/test-releases.sh add 0.2.0-rc.2 --installer "$TEMP/B.exe"` again; then make a fake 9.9.9 from its files: `cp -r target/test-releases/releases/download/v0.2.0-rc.2 target/test-releases/releases/download/v9.9.9 && cd target/test-releases/releases/download/v9.9.9 && for f in Padboard_0.2.0-rc.2_x64-setup.exe*; do mv "$f" "${f/0.2.0-rc.2/9.9.9}"; done && cd - && scripts/test-releases.sh remove 0.0.0`; *Rechercher*, *Télécharger* | 9.9.9 is offered, but the download is refused (*pas signé pour cette version*): the signatures say 0.2.0-rc.2 and another file name |
| Stable channel | Turn **Versions de test** off, *Rechercher* | *Padboard est à jour* (the test releases are release candidates; 9.9.9 too is refused: remove it first with `scripts/test-releases.sh remove 9.9.9`) |
| Automatic check off | Turn *Rechercher automatiquement* off, quit, start again, wait 30 s | No `GET /api/releases` in the server window |
| Automatic check on | Turn it on | One `GET /api/releases` at once |
| Refusal kept | Tampered installer as above, then *Télécharger* within 10 s of the launch | The refusal stays shown after the automatic check (10 s after launch) |
| Still ready | Reinstall A, start it, *Télécharger*, then *Quitter Padboard* **without** running the file; start A again (same variables) | *La version 0.2.0-rc.2 est téléchargée et vérifiée.* with the same file and *Afficher le fichier* (no Explorer opened by itself at launch); it stays after the automatic check |
| Not installed | Same, but delete the downloaded file before starting A again | *L’installation de la version 0.2.0-rc.2 n’a pas abouti.*, with *Que faire ?* (opens *If your antivirus blocks Padboard*) and *Voir la version*; the next launch no longer shows it |
| Network down at launch | Stop the server (Ctrl+C), start A, wait 20 s; start the server again | No error shown (*Pas encore vérifié.*); `app.log`: *automatic update check failed (not shown)* then *next update check in 5 min*; 5 min later one `GET /api/releases` and the update is offered |

### Real update with an antivirus (each release candidate)

The checks above use a local test server and installers built on the PC.
Before a release, do one real update on a Windows PC set up like a user's,
with **Bitdefender active** (real-time protection and *Advanced Threat
Control* on, no exception for Padboard):

1. Install release candidate N from its GitHub release (installer
   downloaded with the browser), turn on *Versions de test*.
2. Publish release candidate N+1 (for v0.2.0: rc.1 then a minimal rc.2).
3. In Padboard N: *Rechercher*, *Télécharger*: the Explorer opens on the
   installer in *Downloads*; *Quitter Padboard*, run the file, follow the
   wizard. (Up to 0.2.0-rc.2, Padboard started the installer itself: never
   use *Installer* in those versions, see section 8.) The local test
   releases above cannot replace this step on such a PC: the silent
   `A.exe /S` is itself taken by Bitdefender ATC (section 9.2).
4. Expect: no detection, Padboard N+1 starts, configuration kept. Note any
   Bitdefender event (name, process chain) and report it as a false
   positive (`docs/install-windows.md`).

### Afterwards

1. Quit Padboard, stop the server (Ctrl+C), close the PowerShell window
   (the variables go with it).
2. *Settings → Apps* → uninstall Padboard (leave *delete the app data*
   unticked), then install the official installer of the version noted
   before (release page), and check *Settings → Apps* shows it.
3. Delete `%TEMP%\padboard-update-test`, `%TEMP%\A.exe`, `%TEMP%\B.exe`,
   `%TEMP%\v1.json`, `%TEMP%\v2.json` and `target\test-releases`.

## 7. Release candidate 0.2.0-rc.1 (Bitdefender active)

On Hugo's Windows PC, after `git pull`. Report: one table per step
(check / result / remark), the screenshots taken, and every Bitdefender
event copied as shown (detection name, process, path). **Never work around
anything**: no Bitdefender exclusion, no protection turned off; on a
detection, stop, note it and ask Hugo.

### 7.0 Before starting

- rc.1 is a **draft** pre-release: its files only download with `gh`
  logged in to Hugo's account. So the tablet update from the PC and the
  update check **cannot see rc.1** while it is a draft: not a defect.
- Note: the installed Padboard version (*Settings → Apps*); Bitdefender's
  state (real-time protection and *Advanced Threat Control* **on**, no
  exception for Padboard: screenshot); `where.exe adb`; the default output
  and microphone volume and mute states (restore them exactly at the end).
- Never press a keyboard shortcut button of the tablet during these tests.

### 7.1 Download and check (PowerShell, new folder)

```powershell
mkdir $env:TEMP\padboard-rc1; cd $env:TEMP\padboard-rc1
gh release download v0.2.0-rc.1 --repo Hugoambiehl/Padboard -p "Padboard_0.2.0-rc.1_x64-setup.exe" -p "SHA256SUMS" -p "SHA256SUMS.sig"
Get-FileHash .\Padboard_0.2.0-rc.1_x64-setup.exe
Select-String "x64-setup.exe$" .\SHA256SUMS
```

Expect the same SHA-256 on both lines:
`aa792befcec7a285341d39767cc1fff8e1cbd4fb723585cc6e8820d0e2ea070f`. Note
any Bitdefender reaction to the download.

### 7.2 Install by hand, Bitdefender active

Quit Padboard if it runs (notification area icon → *Quit Padboard*), then
run the installer **from the Explorer** (double click), as a user would.
SmartScreen: *More info* → *Run anyway* (unsigned installer, expected).
Follow the wizard, leave *Run Padboard* ticked.

| Check | Expect |
|---|---|
| Bitdefender during and after the install, and 5 min after the first launch | No detection, no quarantine (else: screenshot of the notification and of Bitdefender's history, exact detection name, and stop) |
| UAC | No prompt (per-user install) |
| *Settings → Apps* | One Padboard entry, **0.2.0-rc.1** (not two installs side by side) |
| *Connexions* → *À propos* | *Padboard version 0.2.0-rc.1*; previous configuration kept (profiles, buttons) |
| *À propos* → *Licences* | Padboard first, then *Téléchargé à la demande, non inclus dans Padboard* (Android SDK Platform-Tools 37.0.3 · Google LLC) |
| *Mises à jour*, *Versions de test* on, *Rechercher* | *Padboard est à jour* (rc.1 is the newest visible: expected) |

### 7.3 "Installer adb", Bitdefender active

No adb may be found first: if `where.exe adb` finds winget's,
`winget uninstall Google.PlatformTools`, sign out and in, start Padboard,
and check the *Appareils USB* card says *adb est introuvable…*.

Run every row of **"Installer adb (from 0.2)"** (section 2) in order, *PATH
first* last. Also:

| Check | Expect |
|---|---|
| Bitdefender during the download and the first run of `adb.exe` | No detection (else: screenshot, exact name, stop) |
| `Get-AuthenticodeSignature "$env:LOCALAPPDATA\io.github.hugoambiehl.padboard\platform-tools\*.exe","$env:LOCALAPPDATA\io.github.hugoambiehl.padboard\platform-tools\*.dll"` | `Valid`, signer `CN=Google LLC` for adb.exe, fastboot.exe, AdbWinApi.dll, AdbWinUsbApi.dll |
| `padboard.log` (`%APPDATA%\io.github.hugoambiehl.padboard\`) | *the user accepted the Android SDK license*, then *platform-tools installed*; no error |
| *Supprimer adb*, then *Installer adb…* again | Removed then installed again without error; another program's adb server (Touch Portal) keeps running (from 0.2.0-rc.2) |

*PATH first*: reinstall winget's copy if Hugo wants it
(`winget install Google.PlatformTools`, sign out and in) and check the card
then shows winget's adb.

### 7.4 Tablet over USB

The tablet (SM-T580, LineageOS 19.1) is **in kiosk mode** and on
**0.2.0-rc.1** (updated from the Linux PC before). Do not leave kiosk mode.

1. Plug it in; accept *Allow USB debugging?* if asked (new PC, new key).
2. Section 2, steps 2 to 4.

| Check | Expect |
|---|---|
| Driver | Recognized. Note which driver Windows uses (Device Manager → the tablet → *Driver*: Samsung's or Microsoft's). If `adb devices` is empty: *If adb does not see the tablet* in `docs/install-windows.md`, note what was needed |
| *Appareils USB* | *Prête : port 47321 redirigé*, *Padboard 0.2.0-rc.1*, kiosk active; no *Mettre à jour* button (same version) |
| Tablet | The grid of the profile shown on the PC, USB pill; stays locked in kiosk mode |
| A few non-keyboard buttons | Media, volume, microphone: the action happens and the state shows on the tablet (restore the sound exactly afterwards) |
| Unplug, plug again | *Connexion au PC perdue* after ~1 s, reconnects by itself when plugged again |

### 7.5 Afterwards

Leave rc.1 installed and Bitdefender on; restore the sound noted in 7.0;
delete `%TEMP%\padboard-rc1`; send the report. The real update rc.1 → rc.2
with Bitdefender active: section 8.

## 8. Release candidate 0.2.0-rc.2: real update from rc.1 (Bitdefender active)

Same PC and same rules as section 7 (report tables, every Bitdefender
event copied, never work around anything). Padboard **0.2.0-rc.1**
installed from its release (section 7), Bitdefender on with no exception.
rc.2 is **published** as a pre-release (a draft is invisible to the
updater and to the tablet update).

### 8.0 Before starting

- Note: the installed version (*Settings → Apps*: 0.2.0-rc.1); Bitdefender's
  state (screenshot); `where.exe adb`; whether Touch Portal runs; the
  default output and microphone volume and mute states (restore them
  exactly at the end).
- Copy `%APPDATA%\io.github.hugoambiehl.padboard\padboard.log` aside (it
  starts over at each launch).
- Never press a keyboard shortcut button of the tablet.

### 8.1 Update the PC from Padboard

| Check | Do | Expect |
|---|---|---|
| Found | *Connexions* → *À propos* → *Mises à jour*, *Versions de test* on, *Rechercher* | *0.2.0-rc.2* available (header badge too) |
| Install | *Installer* | Download, signature checked, then Padboard closes and the installer opens **as a wizard** (not silently: expected while it is unsigned); SmartScreen may ask (*More info* → *Run anyway*); follow it, *Run Padboard* ticked |
| Bitdefender | During the download, the install and 5 min after the first launch | No detection, no quarantine, no *Advanced Threat Control* event (else: screenshot, exact name, process chain, stop) |
| Version | *À propos*; *Settings → Apps* | *0.2.0-rc.2*; one Padboard entry (not two side by side) |
| Kept | Profiles, buttons, paired tablets, Wi-Fi setting, *Versions de test*, adb location | Unchanged |
| No failure notice | *Mises à jour* | No *L’installation de la version … n’a pas abouti* (`update-pending.json` cleared) |

### 8.2 "Supprimer adb" next to Touch Portal

Touch Portal running (its adb server up). If Padboard's downloaded copy
was removed, *Installer adb…* first.

| Check | Do | Expect |
|---|---|---|
| Remove | *Appareils USB* → **Supprimer adb** | The downloaded copy is gone; `padboard.log`: *adb server started by another program: left running* with Touch Portal's `adb.exe` path |
| Touch Portal | Right after, in Touch Portal | Its Android connection still works (its server was not stopped) |
| Put back | *Installer adb…* again if wanted | Installed without error |

Report also the section 2 row *Remove, another program's server* if
Touch Portal is not installed.

### 8.3 Update the tablet from the PC

The tablet on **0.2.0-rc.1**, plugged in over USB. First turn **kiosk mode
on** again (*Appareils USB* → *Activer le mode kiosque*): rc.2's kiosk
exit logging then follows it from the update on.

| Check | Do | Expect |
|---|---|---|
| Offered | *Appareils USB* | *Padboard 0.2.0-rc.1* and **Mettre à jour vers 0.2.0-rc.2** |
| Update | **Mettre à jour vers 0.2.0-rc.2** | Within a minute: *Padboard 0.2.0-rc.2*; the tablet shows Padboard again by itself (no launcher in between, kiosk) and reconnects |
| Still kiosk | `adb shell dpm list-owners` | Padboard listed; status bar hidden, locked in |
| Bitdefender | During the APK download (`%APPDATA%\…\updates\`) and `adb install` | No detection |
| Logs | `adb logcat -d -s Kiosk`; `padboard.log` | No *leaving kiosk mode*; no *the tablet left kiosk mode* |

Then the tablet checks of `docs/tablet-test-plan.md` (section 0.2.0-rc.2)
can run with this PC.

### 8.4 Afterwards

Leave rc.2 installed and Bitdefender on; restore the sound noted in 8.0;
send the report with both `padboard.log` files (before and after the
update).

### 8.5 Results (reported 2026-11-16): the in-app install fails

Bitdefender active, *Advanced Threat Defense* on, no exception for
Padboard.

| Check | Result | Remark |
|---|---|---|
| 8.1 Found | OK | *Versions de test* + *Rechercher*: rc.2 offered, header badge |
| 8.1 Install | **FAIL** | rc.1 started the checked installer (SHA-256 `767172bd…151e`) at 23:00:09; 28 s later Bitdefender ATC classified it `Atc4.Detection` and quarantined 9 files: the installer, rc.1's `padboard-desktop.exe`, `preferences.json`, `update-pending.json`, 3 Microsoft `IdentityCache` files and WebView2's `Crashpad\settings.dat`. The wizard never showed (even in `basicUi`) |
| Manual install right after | **FAIL** ×3 | Double-click on the same installer: NSIS *Erreur lors de l'ouverture du fichier en écriture : …\padboard-desktop.exe*, no file created, no handle, no notification, no quarantine. A PowerShell write test in the same folder passed at the same time: the installer was blocked, not the folder |
| After a PC restart | OK | The same installer, by hand, installed with no exception; profiles and preferences kept |
| First launch after the restart | Issue | The update check failed (*error sending request*, network not ready yet) and the next one was 24 h later |
| VirusTotal (rc.2 installer) | 1/71 | SecureAge only; Bitdefender does not detect it statically, only by behaviour (ATC) when Padboard starts it |

Conclusion: a Bitdefender user could lose Padboard without any message.
From rc.3 Padboard never starts an unsigned installer: it downloads and
checks it, then shows it in the Explorer (section 9); a failed automatic
check is retried after 5 then 30 minutes, silently. 8.2 and 8.3 were not
reported in this round: run them in section 9.

## 9. Release candidate 0.2.0-rc.3: update from rc.2 (Bitdefender active)

Same PC and rules as sections 7 and 8. rc.3 is **published** as a
pre-release. **rc.2 still has the old *Installer* button, which starts the
installer itself (the failure of 8.5): never click it.** So the update to
rc.3 is made by hand once, and the new path (Explorer) is checked from rc.3
itself, with local test releases (section 6) until rc.4 exists.

### 9.0 Before starting

As 8.0 (version: 0.2.0-rc.2 or whatever is installed; Bitdefender state;
`where.exe adb`; Touch Portal; sound; copy `padboard.log` aside). If 8.5
left Padboard broken, restart the PC first.

### 9.1 rc.2 → rc.3 by hand

| Check | Do | Expect |
|---|---|---|
| Found | In rc.2: *Mises à jour*, *Versions de test* on, *Rechercher* | *0.2.0-rc.3* available (badge). **Do not click *Installer*** |
| Download | *Voir la version*: download `Padboard_0.2.0-rc.3_x64-setup.exe` with the browser; `Get-FileHash` | Same SHA-256 as in the release's `SHA256SUMS` |
| Install | Tray → *Quitter Padboard*, then double-click the installer | Wizard, no detection; Padboard 0.2.0-rc.3 starts; profiles, tablets, preferences kept; one entry in *Settings → Apps* |
| Bitdefender | During the install and 5 min after | No detection, no quarantine, no ATC event |
| Silent retry | Restart the PC; Padboard starts with the session if that is on (else start it at once) | No update error shown even if the network comes up late; `padboard.log`: either *no update* / *update available*, or *automatic update check failed (not shown)* followed by *next update check in 5 min* |

### 9.2 The new update path, from rc.3: postponed to 0.2.0

**Not run with local test releases** (decided 2026-11-16): with
Bitdefender active, section 6's `A.exe /S` started from PowerShell was
taken by ATC (`Atc4.Detection`, 19:50): the test installer, the installed
`padboard-desktop.exe`, `uninstall.exe` and both shortcuts quarantined,
the whole process chain killed, a firewall block rule added for each
executable. A locally built, unsigned installer run silently by a script
is the pattern ATC takes; section 6 stays for PCs without such an
antivirus.

Run instead **when 0.2.0 is published**, with the real update from the
official **rc.4** (section 10 installs it; Bitdefender active, no
exception, *Versions de test* on):

| Check | Do | Expect |
|---|---|---|
| Found | *Rechercher* | *0.2.0* available (badge) |
| Not started by Padboard | *Télécharger* | Downloaded and checked; the Explorer opens on `Padboard_0.2.0_x64-setup.exe` in *Downloads*; no installer process starts until you run it; **no Bitdefender event** during the download and while Padboard runs |
| Show again | Close the Explorer, *Afficher le fichier* | The Explorer opens again on the file |
| Run by the user | *Quitter Padboard* (in the card), double-click the file; previous version found: **Désinstaller avant d'installer** | Wizard, no detection; rc.4 is uninstalled as an update (no confirmation, no *Supprimer les données de l'application*; if it shows anyway, leave it **unticked** and report it); 0.2.0 starts; profiles, preferences, *Versions de test* kept; one entry in *Settings → Apps* |
| No failure notice | *Mises à jour* | No *L’installation de la version … n’a pas abouti* |
| Firewall | Bitdefender's firewall rules | No new rule for `padboard-desktop.exe` |

### 9.3 USB, adb and tablet

8.2 ("Supprimer adb" next to Touch Portal) and 8.3 (tablet update from
the PC, kiosk on first, to **0.2.0-rc.3**), unchanged.

### 9.4 Afterwards

Reinstall the official rc.3 if section 6 replaced it (*Afterwards* of
section 6); restore the sound; send the report with the `padboard.log`
files.

### 9.5 Results (reported 2026-11-16)

| Check | Result | Remark |
|---|---|---|
| 9.1 rc.2 → rc.3 by hand | OK | Tray, silent retry after a restart, single instance OK |
| 9.2 | Postponed | To the real update to 0.2.0, from rc.4 (see 9.2): done, see 9.6 |
| 9.3 (8.2, 8.3) | OK | "Supprimer adb" next to Touch Portal; kiosk on, then tablet updated from the PC in 4 s; the new exit gesture (bottom-left corner) tried by finger |

Found during this round, fixed or documented in rc.4 (section 10):

1. After an ATC detection, Bitdefender silently adds **firewall rules**
   blocking `%LOCALAPPDATA%\Padboard\padboard-desktop.exe`: by path, so
   they survive a reinstall, and the update check fails (*error sending
   request*) with nothing shown. Documented (`install-windows.md`).
2. The **autostart `Run` value** (`HKCU\…\Run\Padboard`) was gone after
   the remediation. Tauri's uninstaller also removes it when the next
   installer runs it as a plain uninstall (*Désinstaller avant
   d'installer*). rc.4 records the choice and writes the value again at
   launch.
3. During an update by double-click, the old version's uninstall step
   offered **Supprimer les données de l'application**: easy to tick by
   mistake, and the whole configuration is lost (PC identity, TLS key,
   pairings, profiles). From rc.4 the installer runs it as an update
   (`/UPDATE /P`, `src-tauri/windows/installer.nsi`).
4. The PC described the **new exit gesture** while the connected tablet
   still had the old version. rc.4 describes the gesture of the version
   installed on the tablet.
5. The installer showed NSIS's **default images** (the blue computer).
   rc.4 has Padboard's (`scripts/icons.mjs`).

### 9.6 Results of 9.2: rc.4 → 0.2.0 (reported 2026-11-17)

Official rc.4 → published 0.2.0, Bitdefender active, no exception,
*Versions de test* on.

| Check | Result | Remark |
|---|---|---|
| Found | OK | *Rechercher*: *update available version=0.2.0* |
| Not started by Padboard | OK | *Télécharger*: `Padboard_0.2.0_x64-setup.exe` in *Downloads*, *installer downloaded and checked*, then *not started by Padboard* (`no trusted publisher in this build`); SHA-256 `599289e6…4aaf4ed08` = `SHA256SUMS`; no installer process until the double-click; no Bitdefender event |
| Show again | OK | *Afficher le fichier*: the Explorer opened again on *Downloads*, the file selected |
| Run by the user | OK | *Quitter Padboard* in the card, double-click: Padboard's images; *Déjà installé* page, *Désinstaller avant d'installer*; no confirmation page, no *Supprimer les données de l'application*; install folder unchanged; 0.2.0 started (*update installed version=0.2.0*), tablet reconnected over USB in 4 s. `identity`, `profiles`, `paired-devices`, `obs`, `tls-key`, `preferences` unchanged byte for byte (*Versions de test* kept); one entry in *Settings → Apps* (0.2.0); `Run` value and `StartupApproved` (`02…`) unchanged (*entry refreshed*); Start menu and desktop shortcuts kept |
| No failure notice | OK | No *… n’a pas abouti* in *Mises à jour* |
| Firewall | OK | No ATC detection, no quarantine, no ATC / ctc file during the install and 5 min after (21:38 → 21:44). One new rule, before the install: a **temporary allow** for the running rc.4 (`--hidden`), added when it downloaded the installer (as in 10.5); nothing during the install or for 0.2.0 |
| Tablet (8.3) | OK | Kiosk on, USB card: 20004 → 20099 (0.2.0) in 5 s; still device owner, lock task `LOCKED`, grid shown; `<config>/updates` keeps only the 0.2.0 APK |
| Sound | OK | Same as before the test, nothing to restore |

Remarks:

1. During an update the installer still shows the folder page
   (*Choisissez le dossier d'installation*, prefilled with the current
   one). A different folder would install beside the old path: the `Run`
   value is written again at launch, but shortcuts, a taskbar pin and
   Bitdefender's rules by path keep pointing to the old one.
2. The *Déja installé.* / *La version ancien* typos of Tauri's NSIS
   language file are still there (10.5, remark 1).

## 10. Release candidate 0.2.0-rc.4: update from rc.3 (Bitdefender active)

Same PC and rules as sections 7 to 9. rc.4 is **published** as a
pre-release. The update is the new path of rc.3: Padboard downloads and
shows the installer, you run it.

### 10.0 Before starting

As 9.0, plus:

- In Bitdefender (*Protection* → *Firewall* → *Rules*): note then delete
  the rules for `padboard-desktop.exe` left by section 9.2's detection
  (`install-windows.md`, *If your antivirus blocks Padboard*).
- Note the autostart state, to restore it at the end:
  `Get-ItemProperty HKCU:\Software\Microsoft\Windows\CurrentVersion\Run | Select-Object Padboard`,
  and Padboard's line in *Task Manager* → *Startup apps*.
- In rc.3: *Connexions* → *Démarrage*, *Lancer Padboard à l'ouverture de
  session* **on** (for 10.1's checks).

### 10.1 rc.3 → rc.4 (a: no data deletion offered)

| Check | Do | Expect |
|---|---|---|
| Found | In rc.3: *Versions de test* on, *Rechercher* | *0.2.0-rc.4* available (badge); no *error sending request* in `padboard.log` once the firewall rules are gone |
| Shown | *Télécharger* | The Explorer opens on `Padboard_0.2.0-rc.4_x64-setup.exe` in *Downloads*; `Get-FileHash` = `SHA256SUMS`; no Bitdefender event |
| Images (d) | Double-click the file **while rc.3 still runs** | Welcome and finish pages: Padboard's dark sidebar (violet icon, coloured tiles); other pages: Padboard's header. No blue computer |
| Padboard running | *Désinstaller avant d'installer*, *Suivant* | The installer asks to close Padboard (OK / Cancel). *Annuler*: back on the same page, nothing uninstalled. Then *Suivant* again, *OK*: Padboard closes |
| No deletion offered | (continued) | rc.3's uninstaller **shows no confirmation page and no *Supprimer les données de l'application***: only a short progress window that closes by itself, then the install. If the checkbox shows anyway: leave it **unticked**, finish, and report a) as failed |
| Kept | rc.4 starts | Profiles, preferences, *Versions de test*, paired tablets kept (the tablet reconnects without a PIN: same PC identity and key); Start menu and desktop shortcuts and a taskbar pin kept; one entry in *Settings → Apps*; the `Run` value still there |
| Bitdefender (`/P` uninstall) | Bitdefender active, update rc.3 → rc.4 by double-click | **No ATC detection, no quarantine, no new firewall rule during the install and 5 min after** |

The installer now runs the old `uninstall.exe` with `/P` (no window), a
child process started without a visible window: close to the pattern ATC
took in 9.2 (`A.exe /S` started by a script). If ATC reacts: report it,
restart the PC, reinstall rc.4 by hand (*If your antivirus blocks
Padboard*, `install-windows.md`), and the fallback for rc.5 is to drop
`/P` and keep `/UPDATE` in `src-tauri/windows/installer.nsi`. The
uninstaller's window then shows; its data is still never deleted
(`/UPDATE` skips it). Uninstallers from rc.4 on hide the *Supprimer les
données de l'application* checkbox in that mode, but those of 0.1.0 to
rc.3 (Tauri's own) still **show it, without effect**. The template's
comments and its test change with it.

### 10.2 Start with the session (b)

Quit Padboard (tray → *Quitter Padboard*) before each registry change.

| Check | Do | Expect |
|---|---|---|
| Choice recorded | First launch of rc.4 (10.1) | `padboard.log`: *start with the session: choice recorded from the entry* `on=true` (once; later launches: *entry refreshed*) |
| Written again | `Remove-ItemProperty HKCU:\Software\Microsoft\Windows\CurrentVersion\Run -Name Padboard`, start Padboard | `padboard.log`: *the entry was missing (removed outside Padboard: uninstaller, security software, Task Manager…), written again* (up to 0.2.x: *the entry had disappeared (removed by another program)*); the value is back: `"…\padboard-desktop.exe" --hidden`; *Démarrage* on |
| Task Manager respected | *Task Manager* → *Startup apps* → Padboard **Disabled**; quit; remove the `Run` value again; start Padboard | The value is written again (log as above), but Padboard **stays Disabled** in the Task Manager; restart the PC: Padboard does not start. Then set it back to **Enabled** |
| Turned off | *Démarrage* off, quit, start Padboard | No `Run` value, nothing written again |
| Restart | *Démarrage* on, restart the PC | Padboard starts hidden in the tray |

### 10.3 Tablet (c)

| Check | Do | Expect |
|---|---|---|
| Gesture text | Tablet in kiosk mode on rc.3, USB card | *… coin en bas à gauche …* (rc.2 and later). With a tablet still on 0.1.0 or rc.1, if one is at hand: *… coin en haut à droite … (sa version actuelle …)* |
| Update | 8.3 to **0.2.0-rc.4** | Updated from the PC; the text is unchanged (bottom-left) |

### 10.4 Afterwards

Restore the autostart state noted in 10.0 (and the Task Manager line),
the sound, then send the report with the `padboard.log` files. rc.4 stays
installed: 9.2 runs from it when 0.2.0 is published.

### 10.5 Results (reported 2026-11-17)

| Check | Result | Remark |
|---|---|---|
| 10.0 | OK | No firewall rule left for `padboard-desktop.exe`, quarantine empty, *Démarrage* already on |
| Found | OK | rc.3 offered 0.2.0-rc.4 at launch, no request error |
| Shown | OK | *Télécharger*: the Explorer opened on the file selected in *Downloads*, not started (`no trusted publisher in this build`); SHA-256 = `SHA256SUMS`; no Bitdefender event |
| Images (d) | OK | Padboard's sidebar and header |
| Padboard running | OK | Asked to close Padboard; *OK* closed rc.3. *Annuler* was checked afterwards by running the rc.4 installer again over rc.4: the same-version page (*Ajouter/Réinstaller* · *Désinstaller Padboard*) takes the same path; *Désinstaller Padboard*, *Suivant*, *Annuler*: back on that page, Padboard still running, installed files unchanged, no uninstaller started |
| No deletion offered (a) | OK | No confirmation page, no checkbox |
| Kept | OK | `identity`, `profiles`, `paired-devices`, `obs`, `tls-key` unchanged byte for byte; `preferences.json` only gained `"autostart": true`; tablet reconnected without a PIN; Start menu and desktop shortcuts kept; one entry in *Settings → Apps* (0.2.0-rc.4); `Run` value kept |
| Bitdefender (`/P` uninstall) | OK | No ATC detection, no quarantine, no ATC / ctc file from 17:54 to 18:01 and later. One new firewall rule: a **temporary allow** for the running rc.3 (`--hidden`), added when it downloaded the installer; nothing for the installer or the uninstaller |
| 10.2 Choice recorded | OK | `choice recorded from the entry on=true` at rc.4's first launch |
| 10.2 Written again | OK | Value removed, Padboard started: written again, same content, `StartupApproved` untouched (`02…`) |
| 10.2 Task Manager respected | OK | Disabled (`StartupApproved` `03…`), value removed, Padboard started: value written again, `StartupApproved` unchanged; after a restart Padboard did not start. Enabled again |
| 10.2 Turned off | OK | *Démarrage* off: value removed; quit and started again: nothing written |
| 10.2 Restart | OK | Started hidden in the tray, tablet reconnected over USB |
| 10.3 Gesture text (c) | OK | Tablet on rc.3, in rc.3 then in rc.4: *… coin en bas à gauche …* (no tablet below rc.2 at hand) |
| 10.3 Update | OK | 20003 → 20004 over USB in about 3 s; kiosk kept (device owner, lock task); same text |
| 10.4 | OK | `Run` value, `StartupApproved` and sound back exactly as noted in 10.0 |

Remarks:

1. The French texts of the *Déjà installé* page come from Tauri's NSIS
   language file and have two mistakes: *Déja installé.* and *La version
   ancien de Padboard est installée…*. Not from our template.
2. The `/P` uninstaller was too short-lived for the watcher (process list
   every 0.7 s) to see it.
3. Padboard uses Touch Portal's `adb` found in `PATH` (expected order:
   setting, `PATH`, SDK, our copy).

## 11. Release candidate 0.2.1-rc.2: update from 0.2.0 (Bitdefender active)

Same PC and rules as section 10, 0.2.0 installed, Bitdefender active with
no exception. 0.2.1 fixes: the folder page during an update (#12), the
installer's French texts (#10), the OBS scene list (#13), and OBS
freezing while it starts when Padboard runs (#14, found in rc.1, which
rc.2 replaces).

### 11.0 Before starting

As 10.0. Copy `%APPDATA%\io.github.hugoambiehl.padboard` somewhere safe
(11.4 deletes it). In 0.2.0: *Versions de test* **on**.

### 11.1 0.2.0 → 0.2.1-rc.2 by the new path

| Check | Do | Expect |
|---|---|---|
| Shown | *Rechercher*, *Télécharger* | The Explorer opens on `Padboard_0.2.1-rc.2_x64-setup.exe` in *Downloads*; `Get-FileHash` = `SHA256SUMS`; no Bitdefender event |
| French texts | *Quitter Padboard*, double-click the file | Page title **Déjà installé.**, subtitle **Choisissez comment installer Padboard.**, text **La version ancienne de Padboard est installée…**; no *déja*, *continer* |
| No folder page | *Désinstaller avant d'installer* (default), *Suivant* | Straight to the installation: **no *Choisissez le dossier d'installation* page**; no *Supprimer les données de l'application* |
| Kept | 0.2.1-rc.2 starts | Same folder (`%LOCALAPPDATA%\Padboard`); profiles, preferences, paired tablets kept; shortcuts, taskbar pin and the `Run` value kept; one entry in *Settings → Apps* |
| Other choice | Run the same installer again: **Ajouter/Réinstaller un composant**, *Suivant* | No folder page either; configuration kept |
| Bitdefender | Whole section | **No ATC detection, no quarantine, no new firewall rule** |

**Result (2026-11-19)**: passed. The update was made from rc.1
(section 10), installed in `D:\Programme Files\Padboard`: *Rechercher*,
*Télécharger*, SHA-256 checked; rc.2 stayed in that folder, no
`%LOCALAPPDATA%\Padboard`; `Run`, `StartupApproved`, install key and
shortcuts unchanged, one entry in *Settings → Apps*; every configuration
file's hash unchanged (`update-pending.json` removed);
`padboard.log.1` present. *Other choice* passed too (same checks, no
folder page, no data checkbox). Bitdefender: no detection, quarantine
empty, during and 5 min after; one new firewall rule, automatic and
temporary (*allow*), for rc.1's `padboard-desktop.exe` while it
downloaded rc.2 (not seen from 0.2.0 to rc.1), and one for GoPro
Webcam, unrelated.

### 11.2 OBS scene list (#13)

| Check | Do | Expect |
|---|---|---|
| OBS after Padboard | OBS closed; start Padboard, open the editor on an OBS *Changer de scène* button; then start OBS | Once *Connexions* says OBS is connected, the *Scène* list shows OBS's scenes, in OBS's order, **without reopening anything** |
| Created / renamed | In OBS: add a scene, rename another, remove a third | The list follows each change within a second |
| Collection | In OBS: *Collection de scènes* → another one | The list shows the new collection's scenes |

**Result (2026-11-19, rc.2)**: *OBS after Padboard* passed: free text
while OBS was closed, then the 8 scenes without reopening anything, once
Padboard connected (OBS's window frozen, obs-websocket answering, see
11.3). *Created / renamed* postponed while OBS freezes at start (done in
OBS's window); *Collection* skipped.

### 11.3 OBS starting while Padboard runs (#14)

OBS 33 with obs-websocket on, set up in Padboard (*Connexions* → OBS),
GoPro Webcam and the rest as usual. In rc.1, OBS froze while starting
(`AppHangB1`); rc.2 asks nothing while OBS loads, then waits 10 s after
its scenes are loaded before connecting for real.

| Check | Do | Expect |
|---|---|---|
| 5 starts | Padboard running, OBS closed. Start OBS, wait until it is fully open and *Connexions* says OBS is connected, use one OBS button from the tablet, close OBS; **5 times** | **OBS never freezes** (no *ne répond pas*, no `AppHangB1` in *Observateur d'événements → Journaux Windows → Application* at those times); each time OBS is connected about 10–20 s after it opens, the buttons follow it |
| Log | `padboard.log`, for one start | *OBS not reachable* (once), then *connecting to OBS at ws://… (only checking that it has loaded)*, *OBS is still loading (207 not ready)* (maybe a few times), *OBS has loaded its scenes: waiting 10 s for it to finish starting*, *connecting to OBS at ws://…*, *connected to OBS*, the *OBS request* / *OBS answered* lines, *OBS request GetInputMute (one batch)* then *OBS answered GetInputMute* with the input count; no *OBS refused an initial request* |
| Previous log | Quit and start Padboard again | `padboard.log.1` next to `padboard.log` holds the previous launch's log |

If OBS freezes: note the time, do not restart Padboard first (its log
would move to `padboard.log.1`, which is kept, but a second restart would
erase it), copy both `padboard.log` files and the OBS log of that start
(*Aide → Fichiers journaux → Afficher les fichiers journaux*).

**Result (2026-11-19, rc.2): OBS froze, without Padboard too.** The first
start froze (`AppHangB1`) although rc.2 behaved as designed: check
connection (`GetVersion` only, no 207) about 4 s after OBS opened, real
session 10 s later, answered at once while OBS's window was already
frozen. OBS's wait chain: its own threads waiting on each other, no other
process. Then two series of 3 starts, a watcher listing every TCP client
of port 4455 every 250 ms:

| Series | Padboard | Clients of 4455 | Frozen |
|---|---|---|---|
| A | Quit | None | **3 / 3** (`AppHangB1`) |
| B | Running, *Piloter OBS* off | None | **3 / 3** (`AppHangB1`) |

Every start froze the same way, 8–9 s after OBS opened: OBS starts GoPro
Webcam (≈ 5 s), the StreamElements plugin removes the scene *Scene* and
reloads its sources, the media source *Trailer Ligue F1 1* reads its
settings twice (*UDTA parsing failed*), and that is the last line of
OBS's UI thread; *ne répond pas* about 5 s later, still frozen after
2 minutes. Plugins besides OBS's own: StreamElements (obs-streamelements-core
26.9.4), Stream Deck (5.5.4.2), Logitech (`logi_obs_plugin_x64`); OBS
33.0.1 runs as administrator. So this freeze is OBS's (or a plugin's, in
this scene collection), not Padboard's: **it does not block 0.2.1**. The
rc.2 changes stay (check before connecting, 10 s wait, one
`GetInputMute` batch, `padboard.log.1`): they ask nothing during the
load. The 5 starts with a tablet button could not be run (OBS frozen
every time).

To do (Linux session): the check connection is cut instead of closed
(OBS logs close code 1006 *End of File*): send a WebSocket close and
wait for OBS's before dropping it.

### 11.4 First installation on an empty folder

| Check | Do | Expect |
|---|---|---|
| Removed | *Settings → Apps* → Padboard → *Désinstaller*, tick **Supprimer les données de l'application** | Padboard, its folder and its data gone |
| Folder page | Run the 0.2.1-rc.2 installer | No *Déjà installé* page; the **folder page shows**, on `%LOCALAPPDATA%\Padboard`; install, Padboard starts as new (demo profile) |
| Restored | Quit Padboard, copy the saved folder back to `%APPDATA%\io.github.hugoambiehl.padboard`, start Padboard | Your profiles and pairings are back |

**Result (2026-11-19, rc.2)**: passed. The uninstall with the data
removed the program folder, both data folders (`%APPDATA%` and
`%LOCALAPPDATA%\io.github.hugoambiehl.padboard`), the `Run` value, the
install and uninstall keys and the shortcuts; only Windows's own
`StartupApproved\Run` value stayed (harmless without `Run`). The folder
page showed `%LOCALAPPDATA%\Padboard`, changed to `D:\Programme
Files\Padboard`; Padboard started as new (*Démo*, autostart and test
versions off). Both data folders restored (hashes checked): profiles,
pairings and settings back, the `Run` value written again at launch
(logged as *removed by another program*: here, our uninstaller), the
tablet reconnected over USB once its app ran (11.5).

### 11.5 Tablet

8.3 to **0.2.1-rc.2** (versionCode 20102), the tablet in kiosk mode:
updated from the PC, kiosk mode back by itself.

**Result (2026-11-19)**: passed, without touching the tablet. Kiosk mode
turned on from the USB card (no secure lock screen, no account: the lock
screen went away by itself, tablet connected 2 s later), then the USB
update 20099 → 20102 (APK checked, `adb install -r`), kiosk mode back by
itself, connected again 2 s later (`adb exec-out screencap`). The tray
(tooltip, menu, *Ouvrir Padboard*, closing hides, second launch shows
the running window) passed too.

### 11.6 Afterwards

Restore the autostart state noted in 11.0, the sound, then send the
report with the `padboard.log` files.

## 12. Release candidate 0.2.2-rc.1: "Installer adb" again (Bitdefender active)

Same PC and rules as section 11, 0.2.1 installed. On 2026-11-19 Google
republished the Platform-Tools 37.0.3 archive under the same version:
0.2.1 refuses every download (*SHA-256 mismatch*, reported by a user).
0.2.2 pins the new archive (8 188 601 bytes, SHA-256 `89d10836…4f09d`)
and explains a refused download in the dialog and in `padboard.log`.

### 12.0 Before starting

As 11.0 (no folder deleted here). In 0.2.1: *Versions de test* **on**.
No other adb in `PATH` (the USB card must offer *Installer adb…*): if
Padboard's copy is installed, *Supprimer adb* first.

### 12.1 0.2.1 → 0.2.2-rc.1

| Check | Do | Expect |
|---|---|---|
| Update | *Rechercher*, *Télécharger*, *Quitter Padboard*, run the file | As 11.1: no folder page, configuration and `Run` value kept, one entry in *Settings → Apps* |
| Bitdefender | Whole section | No detection, no quarantine |

**Result (2026-11-26)**: passed. Before: both data folders saved
(`%APPDATA%` and `%LOCALAPPDATA%\io.github.hugoambiehl.padboard`, 304
files, every SHA-256 checked, Padboard quit: WebView2 locks four cache
files while it runs). *Rechercher*: *update available
version=0.2.2-rc.1*; *Télécharger*: *installer downloaded and checked*,
*not started by Padboard* (`no trusted publisher in this build`), SHA-256
`e3fb89c7…b4779ab3d5b` = `SHA256SUMS`. *Quitter Padboard* in the card,
double-click: nothing unusual (no folder page, no data checkbox).
Still in `D:\Programme Files\Padboard`, no `%LOCALAPPDATA%\Padboard`;
`identity`, `obs`, `paired-devices`, `preferences`, `profiles`, `tls-key`
unchanged byte for byte, `update-pending.json` removed; one entry in
*Settings → Apps* (0.2.2-rc.1); `Run` value and `StartupApproved` (`02…`)
unchanged (*entry refreshed*); Start menu and desktop shortcuts kept;
*update installed version=0.2.2-rc.1*, tablet reconnected over USB 2 s
after launch. Bitdefender: no change in quarantine, ATC feedback or
firewall rules for the whole section (12.1 to 12.3).

### 12.2 Installer adb

| Check | Do | Expect |
|---|---|---|
| Install | *Installer adb…*, tick, *Télécharger et installer* | Within seconds the card shows *Platform-Tools 37.0.3 de Google, téléchargés par Padboard.*; the tablet connects over USB |
| Signatures | `Get-AuthenticodeSignature "$env:LOCALAPPDATA\io.github.hugoambiehl.padboard\platform-tools\*.exe","$env:LOCALAPPDATA\io.github.hugoambiehl.padboard\platform-tools\*.dll"` | `Valid`, signer `CN=Google LLC` for every file |
| Log | `padboard.log` | *the user accepted the Android SDK license*, then *platform-tools installed*; no *not the pinned archive* |
| Again | *Supprimer adb*, then *Installer adb…* again | Removed then installed again without error |

The refused cases (web page, cut transfer, archive changed by Google)
are covered by unit tests; their texts can be seen in the mock
(`?mock&view=connections&adb=missing&tools=changed`, or `html`,
`truncated`, `unexpected`).

**Result (2026-11-26)**: passed. Two adb were in `PATH` (Touch Portal's
and a WinGet `Google.PlatformTools`, both in the user `PATH`, Touch
Portal's also in the machine one), so Padboard was quit and started from
a PowerShell window whose `PATH` dropped both (`where.exe adb`: nothing);
Windows's `PATH` and Touch Portal untouched, its adb server kept running.
*Install*: *the user accepted the Android SDK license: downloading
platform-tools version="37.0.3"*, *platform-tools installed* 1.6 s later,
then *tracking USB devices* with our copy and *adb reverse active*; no
*not the pinned archive*; the card as expected. *Signatures*: the 8
`.exe` and 2 `.dll` `Valid`, `CN=Google LLC`. Our 37.0.3 client used
Touch Portal's running server (port 5037) without conflict. *Again*:
*adb server started by another program: left running* (Touch Portal's
`adb.exe`), *platform-tools removed*, then installed again without
error, signatures `Valid` again. The refused cases' texts: **verified
under Linux** (unit tests and the mock), not run on this PC. Padboard
then started again from the Start menu (usual `PATH`): it uses Touch
Portal's adb found in `PATH`, as expected (setting, `PATH`, SDK, our
copy).

### 12.3 Tablet

8.3 to **0.2.2-rc.1** (versionCode 20201), the tablet in kiosk mode:
updated from the PC, kiosk mode back by itself.

**Result (2026-11-26)**: passed. Tablet on 0.2.1 (20199) in kiosk mode;
*Mettre à jour vers 0.2.2-rc.1*: *tablet APK downloaded and checked*,
*tablet updated over USB from=20199 to=20201* in 5 s, reconnected 2 s
later. Still device owner, lock task `LOCKED`, Padboard in front, no
kiosk exit in `logcat -s Kiosk`; `<config>/updates` keeps only the
0.2.2-rc.1 APK and `SHA256SUMS` (+ `.sig`).

### 12.4 Afterwards

Restore the autostart state noted in 12.0, the sound, then send the
report with the `padboard.log` files.

**Result (2026-11-26)**: autostart unchanged (`Run` value,
`StartupApproved` `02…`), no step touched it. Sound: playback Logitech
PRO X Gaming Headset 100 %, recording Shure MV6 100 %, neither muted,
noted by hand (no audio action run, nothing to restore). The backup of
12.1 is kept until the tester deletes it.

## 13. Release candidate 0.3.0-rc.1: update from 0.2.2, OBS, Android 7 (Bitdefender active)

Same PC and rules as section 12, 0.2.2 installed. 0.3 changes little on
the PC:

- OBS's check connection is closed cleanly (#15);
- the autostart log line is reworded (#16);
- the PC reads a tablet's device owner on Android 7.0, which has no `dpm list-owners`.

On the tablet, the app runs from Android 7.0 (minSdk 24, #21): new
launcher icons for Android 7, and the screensaver's clock rewritten
without `java.time`. It must look exactly as before.

### 13.0 Before starting

- As 12.0. In 0.2.2: *Versions de test* **on**.
- Note the autostart state (`Run` value, *Démarrage* card) and the sound
  (playback and recording devices, volumes, mute), to restore them in 13.6.
- OBS 33 with obs-websocket on, set up in Padboard (*Connexions* → OBS),
  **closed** for now.

**Result (2026-11-26)**: the PC and the tablet were still on
**0.2.2-rc.1** (tablet versionCode 20201), not 0.2.2: the update was
made from there (same installer and update path as 0.2.2). *Versions de
test* on; autostart on (`Run` value `"…\padboard-desktop.exe" --hidden`,
`StartupApproved` `02…`); sound: playback Logitech PRO X Gaming Headset
100 %, recording Shure MV6 100 %, neither muted (read by hand). OBS set
up (`127.0.0.1:4455`, on) and closed. Padboard quit, both data folders
saved to `D:\padboard-backup-0.2.2` (320 files, every SHA-256 checked
against the copy).

### 13.1 0.2.2 → 0.3.0-rc.1

| Check | Do | Expect |
|---|---|---|
| Update | *Rechercher*, *Télécharger*, *Quitter Padboard*, run the file | As 12.1: no folder page, configuration and `Run` value kept, one entry in *Settings → Apps* (0.3.0-rc.1) |
| Bitdefender | Whole section | No detection, no quarantine |

**Result (2026-11-26)**: passed, from 0.2.2-rc.1. *Rechercher*: *update
available version=0.3.0-rc.1*; *Télécharger*: *installer downloaded and
checked*, *not started by Padboard* (`no trusted publisher in this
build`), SHA-256 `a6d03fb5…388293` as published. *Quitter Padboard* in
the card, double-click: no SmartScreen warning, no folder page, no data
checkbox. Still in `D:\Programme Files\Padboard`, no
`%LOCALAPPDATA%\Padboard`; `identity`, `obs`, `paired-devices`,
`preferences`, `profiles`, `tls-key` unchanged byte for byte,
`update-pending.json` removed; one entry in *Settings → Apps*
(0.3.0-rc.1); `Run` value and `StartupApproved` (`02…`) unchanged
(*entry refreshed*); Start menu and desktop shortcuts kept; *update
installed version=0.3.0-rc.1*, tablet reconnected over USB under 1 s
after launch. Bitdefender: no change in quarantine, ATC feedback or
firewall rules for the whole section (13.1 to 13.4).

### 13.2 OBS closes cleanly (#15)

obs-websocket logs every client that leaves:

```
[obs-websocket] [WebSocketServer::onClose] WebSocket client `…` has disconnected with code `…` and reason: …
```

Up to 0.2.2, every check connection logged code `1006` (*End of File*).

| Check | Do | Expect |
|---|---|---|
| Check connection | Padboard running, start OBS, wait until *Connexions* says OBS is connected, then open OBS's log (*Aide → Fichiers journaux → Afficher le fichier journal actuel*) | The check connection (the first client, about 10 s before the real session) has disconnected with code **`1000`**, never `1006` |
| Settings changed | In *Connexions* → OBS, save the settings again (or change the password and put it back) | Padboard disconnects and connects again; in OBS's log, code **`1000`** for the session that ended |
| Still works | One OBS button from the tablet | It acts as before; OBS never freezes (11.3) |

**Result (2026-11-26)**: passed (OBS 33, obs-websocket 5.7.6). Padboard
running, OBS started: the check connection opened at 18:02:15.738 and
*has disconnected with code `1000`* at 18:02:15.756; the real session
connected 10 s later (18:02:25.768), every initial request answered (8
scenes, 33 inputs). Settings saved again: the session *has disconnected
with code `1000`* (18:04:25.493), the new one connected 3 ms later and
got its answers. A scene button from the tablet worked; OBS never froze.

### 13.3 Autostart log (#16)

| Check | Do | Expect |
|---|---|---|
| Written again | *Démarrage* on; quit Padboard; `Remove-ItemProperty HKCU:\Software\Microsoft\Windows\CurrentVersion\Run -Name Padboard`; start Padboard | `padboard.log`: *the entry was missing (removed outside Padboard: uninstaller, security software, Task Manager…), written again*; the `Run` value is back; `StartupApproved` unchanged |

**Result (2026-11-26)**: passed. `Run` value removed with Padboard quit,
Padboard started from the Start menu: `WARN … autostart: start with the
session: the entry was missing (removed outside Padboard: uninstaller,
security software, Task Manager…), written again`; the `Run` value back,
identical; `StartupApproved` still `02…`.

### 13.4 SM-T580 (Android 12L): no regression

The tablet is in kiosk mode, on 0.2.2 (versionCode 20299).

| Check | Do | Expect |
|---|---|---|
| Update | *Mettre à jour vers 0.3.0-rc.1* in the USB card | *tablet updated over USB from=20299 to=30001*; reconnected; still device owner, lock task `LOCKED`, Padboard in front |
| Kiosk seen by the PC | USB card | Kiosk mode shown **on**, as before (`dpm list-owners` path, unchanged on 12L) |
| Screensaver, French | *Écran de veille* card: delay 30 s (the card's shortest); tablet in French; wait | Black screen, clock `HH:mm` (24 h), date like *Jeudi 26 novembre* (capital first letter, no year), the states row as before; it drifts after a minute; a tap wakes it and presses nothing |
| Screensaver, English | Kiosk mode blocks Android's settings: *Libérer la tablette* in the USB card first; tablet in English (*Settings → System → Languages & input → Languages*, English first), open Padboard, wait again | Date like *Thursday 26 November*, clock unchanged |
| Afterwards | Tablet back to French, *Activer le mode kiosque* in the USB card, screensaver delay back to its previous value | Kiosk mode on again |
| Pairing | The tablet keeps its Wi-Fi pairing (unplug USB: it switches to Wi-Fi without a new PIN) | Pairings stored by 0.2.2 still valid (same base64 encoding) |

**Result (2026-11-26)**: passed, except *Pairing* (not applicable).
*Update*: tablet on 0.2.2-rc.1 (20201), kiosk mode; *tablet APK
downloaded and checked*, *tablet updated over USB from=20201 to=30001*
in 3 s, reconnected 1 s later; `versionName=0.3.0-rc.1`, `minSdk=24`;
still device owner, `LOCKED`, Padboard in front. *Kiosk seen by the PC*:
shown on. Grid identical before and after (screenshots). Pages and
folders: the only profile has one page and no folder, so the tester
added test content in the editor, tried pages and folders on the
tablet (no problem), then deleted it: `profiles.json` back identical
byte for byte. *Screensaver,
French*: the card offers 30 s at the shortest (the backend accepts 15 s,
the plan said 15 s): *Jeudi 26 novembre*, `18:10`, nothing on the states
row (nothing muted on Windows, no recording); the clock moved at the
next minute; a tap (adb, on the active scene's tile) woke it, the grid
came back. *Screensaver, English*: kiosk mode left with *Libérer la
tablette* (*the tablet left kiosk mode by=Pc*), `en-GB` first:
*Thursday 26 November*, clock unchanged. *Afterwards*: `fr-FR` only
again, *Activer le mode kiosque* (*kiosk mode enabled*: device owner,
`LOCKED`), delay back to 300 s. *Pairing*: not applicable, the tablet
was never paired over Wi-Fi (`paired-devices.json` empty, PC Wi-Fi off);
Wi-Fi left off.

### 13.5 Android 7 tablet (the tester's own)

The tablet that refused the 0.2 APK ("problème lors de l'analyse du
package"). Note its model and Android version (*Paramètres → À propos*).

| Check | Do | Expect |
|---|---|---|
| Install | `padboard-0.3.0-rc.1.apk` from the release, opened on the tablet (*Sources inconnues* on, Android 7) or `adb install` | Installed; Padboard's icon in the launcher (square, or round on 7.1) |
| USB | USB debugging on, the tablet plugged in | It connects; the grid shows; a button acts on the PC |
| Wi-Fi | *Appairer un appareil* on the PC, the PIN on the tablet | Paired (same short fingerprint on both); unplugged, it stays connected over Wi-Fi |
| Screensaver | Delay 30 s, wait | Clock and date as on the SM-T580 |
| Kiosk (only if the tablet has **no account**) | *Activer le mode kiosque* in the USB card | Kiosk mode on, shown on in the card; leave it with the corner gesture (5 s, then confirm). On Android 7 with 0.3.x the system launcher then comes in front (#24, expected, fixed in 0.4); Padboard still opens from it |

If the tablet cannot run kiosk mode (accounts on it, or a manufacturer
that refuses `set-device-owner`), note Android's message: everything else
is still worth testing.

**Status (2026-11-26)**: postponed. 0.3.0 is released without it: Android
7.0 is checked on the API 24 emulator only (install, USB, pinned TLS,
kiosk mode, silent update, screensaver), never on a real Android 7
tablet yet. The tester's tablet will be tested with 0.3.0
(`padboard-0.3.0.apk`); #21 stays open until then.

### 13.6 Afterwards

Restore the autostart state and the sound noted in 13.0, then send the
report with the `padboard.log` files, OBS's log of 13.2 and the Android 7
tablet's model and version.

**Result (2026-11-26, without 13.5)**: autostart as in 13.0 (`Run`
value, `StartupApproved` `02…`); sound as in 13.0, checked by the tester
(no audio action run); configuration identical to the backup of 13.0
byte for byte. The backup `D:\padboard-backup-0.2.2` is kept until the
tester deletes it. 13.5 is run separately.

## 14. Release candidate 0.4.0-rc.1: update from 0.3.0, "Installer adb", kiosk exit (Bitdefender active)

Same PC and rules as section 13, 0.3.0 installed, the SM-T580 on 0.3.0
(versionCode 30099) in kiosk mode. 0.4 changes:

- "Installer adb" accepts an archive Google republished under the same
  version, when Google's index confirms it (#18). That case cannot be
  produced on demand: here only the usual path is checked, which must not
  change;
- on the tablet, leaving kiosk mode no longer lets the system launcher
  come in front on Android 7 (#24): the app now ends its own lock task
  first. On the SM-T580 (Android 12L) nothing must change.

### 14.0 Before starting

- As 13.0. In 0.3.0: *Versions de test* **on**.
- Note the autostart state (`Run` value, `StartupApproved`, *Démarrage*
  card) and the sound (playback and recording devices, volumes, mute), to
  restore them in 14.4.
- Quit Padboard and save both data folders (as in 13.0, e.g. to
  `D:\padboard-backup-0.3.0`).

### 14.1 0.3.0 → 0.4.0-rc.1

| Check | Do | Expect |
|---|---|---|
| Update | *Rechercher*, *Télécharger*, *Quitter Padboard*, run the file | As 13.1: *update available version=0.4.0-rc.1*, *installer downloaded and checked*, *not started by Padboard*; SHA-256 as published; no folder page, configuration and `Run` value kept, one entry in *Settings → Apps* (0.4.0-rc.1) |
| Bitdefender | Whole section | No detection, no quarantine, no ATC feedback |

### 14.2 "Installer adb": the usual path (#18)

This PC has two other adb in `PATH` (Touch Portal's and WinGet's
`Google.PlatformTools`): as in 12.2, Padboard is started from a
PowerShell window whose `PATH` leaves them out, so the offer shows.
Windows's `PATH` and Touch Portal are not changed; Touch Portal's adb
server may keep running.

1. Quit Padboard (tray icon → *Quitter*).
2. In PowerShell:

   ```powershell
   $env:PATH = ($env:PATH -split ';' | Where-Object { $_ -and -not (Test-Path (Join-Path $_ 'adb.exe')) }) -join ';'
   where.exe adb   # must print nothing
   & 'D:\Programme Files\Padboard\padboard-desktop.exe'
   ```

| Check | Do | Expect |
|---|---|---|
| Install | If Padboard's own copy is there, *Supprimer adb* first; then *Installer adb…*, tick, *Télécharger et installer* | The card shows `…\platform-tools\adb.exe` and *Platform-Tools 37.0.3 de Google, téléchargés par Padboard.*, **no orange line** under it; the tablet connects over USB |
| Log | `padboard.log` | *the user accepted the Android SDK license*, then *platform-tools installed*; neither *not the pinned archive* nor *accepted from Google's index* |
| Folder | `Test-Path "$env:LOCALAPPDATA\io.github.hugoambiehl.padboard\platform-tools\padboard-from-index.json"` | `False` |
| Signatures | As 12.2 (`Get-AuthenticodeSignature … *.exe, *.dll`) | `Valid`, `CN=Google LLC` for every file |
| Back to normal | Quit Padboard, start it from the Start menu | It uses the adb found in `PATH` again (Touch Portal's), as at the end of 12.2 |

The texts of the fallback (orange line, log at WARN) can be seen in the
mock: `?mock&view=connections&adb=missing&tools=index`, then *Installer
adb…*.

### 14.3 SM-T580 (Android 12L): update and kiosk exit (#24)

| Check | Do | Expect |
|---|---|---|
| Update | *Mettre à jour vers 0.4.0-rc.1* in the USB card | *tablet updated over USB from=30099 to=40001*; reconnected; still device owner, lock task `LOCKED`, Padboard in front |
| Exit by the gesture | Hold the bottom-left corner 5 s, confirm *Quitter le mode kiosque* | **Padboard stays in front** (not the launcher); status bar and navigation back; `adb shell dpm list-owners`: no owner; the PC's USB card shows kiosk mode off |
| Kiosk on again | *Activer le mode kiosque* in the USB card | Device owner, `LOCKED`, Padboard in front |
| Exit from the PC | *Libérer la tablette* in *Tablettes connectées* (two clicks) | Same as *Exit by the gesture*; `padboard.log`: *the tablet left kiosk mode* with `by=Pc` |
| Kiosk on again | *Activer le mode kiosque* | As above; leave the tablet in kiosk mode |

### 14.4 Afterwards

Restore the autostart state and the sound noted in 14.0, compare the
configuration with the backup of 14.0 (only `update-pending.json` may
differ), then send the report with the `padboard.log` files.

## 15. Release candidate 0.4.0-rc.2: one screen in kiosk mode, through sleep

0.4.0-rc.1 was never published: rc.2 replaces it. Run section 14 with
0.4.0-rc.2 instead (tablet versionCode 40002), then 15.1 before 14.4.

rc.1 was stopped by a loop seen on the SM-T580: after the PC turned kiosk
mode on, the first wake-up of the screen started the app a second time
(the home entry, `HomeAlias`, beside the activity the PC had started), and
the two connections of the same tablet replaced each other on the PC
every 0.52 s (about 4,000 `session superseded` an hour; the PC's window
seemed to reload every second). rc.2: kiosk mode runs in the home entry
only, one connection per app, a tablet replaced by its own other session
waits longer and longer before taking the PC back, and the PC logs such a
loop.

### 15.1 SM-T580: kiosk mode, sleep, wake-up

The checks of [tablet-test-plan.md](tablet-test-plan.md), section
*Release candidate 0.4.0-rc.2*, with this PC.

### 15.2 Results (reported 2026-11-27)

Section 14 run with 0.4.0-rc.2, then 15.1. The tablet's power button
and touches were simulated with `adb shell input` (tester away), the
PC's window driven through UI Automation.

- **14.0**: 0.3.0 installed, *Versions de test* on; autostart on (`Run`
  value `"…\padboard-desktop.exe" --hidden`, `StartupApproved` `02…`);
  sound given by the tester: playback *Haut-parleurs (Logitech PRO X
  Gaming Headset)* 100 %, recording *Microphone (2- Shure MV6)* 100 %,
  neither muted. The SM-T580 on 0.3.0 (30099) in kiosk mode, still in
  the rc.1 loop (`.MainActivity` t58 + `.HomeAlias` t59). Padboard quit,
  both data folders saved to `D:\padboard-backup-0.3.0` (320 files,
  every SHA-256 checked, `SHA256-manifest.txt` inside).
- **14.1**: passed. *update available version=0.4.0-rc.2* (already
  found by the launch check, again by *Rechercher*); *Télécharger*:
  *installer downloaded and checked*, *not started by Padboard* (`no
  trusted publisher in this build`), SHA-256 `8cb39124…352428` as
  published, no `Zone.Identifier`. *Quitter Padboard*: *quit from the
  window*, *exited*. Installer: no SmartScreen warning, *Déjà installé*
  page (uninstall first, default), no folder page, no data checkbox.
  Still in `D:\Programme Files\Padboard`, no `%LOCALAPPDATA%\Padboard`;
  `identity`, `obs`, `paired-devices`, `preferences`, `profiles`,
  `tls-key` unchanged byte for byte, `update-pending.json` removed at
  launch; one entry in *Settings → Apps* (0.4.0-rc.2); `Run` value and
  `StartupApproved` unchanged (*entry refreshed*); shortcuts kept;
  *update installed version=0.4.0-rc.2*. While the 0.3.0 tablet still
  looped, the new PC logged *this tablet keeps replacing its own session
  (5 in a minute): two copies of the app's connection on the tablet?*
  2 s after launch, as intended. Test-driving note: a keystroke meant
  for the installer reached the Explorer window Padboard had opened on
  the file and started the installer a second time; that second copy
  installed, the first one (still on its welcome page) was closed.
  Bitdefender: no change in quarantine, ATC feedback or firewall rules
  for the whole section.
- **14.2**: passed, after the tablet update. Padboard started with a
  `PATH` without adb (`where.exe adb`: nothing); our copy from 12.2 was
  there, so *Supprimer adb* first: **refused twice with *Accès refusé.
  (os error 5)*** while the 0.3.0 tablet looped: each of its new
  sessions (every 0.5 s) made the PC run `dpm list-owners` with our
  `adb.exe`, so the file was nearly always running (nothing was
  deleted). Once the tablet was on 40002 (no loop): *adb server
  started by another program: left running* (Touch Portal's),
  *platform-tools removed*. *Installer adb…*: *the user accepted the
  Android SDK license*, *platform-tools installed* 1.1 s later,
  *tracking USB devices* with our copy, *adb reverse active*; the card
  shows the path and *Platform-Tools 37.0.3 de Google, téléchargés par
  Padboard.*, no orange line; neither *not the pinned archive* nor
  *accepted from Google's index*; no `padboard-from-index.json`; the 8
  `.exe` and 2 `.dll` `Valid`, `CN=Google LLC`, identical to the 12.2
  copy. *Back to normal*: started from the Start menu, Touch Portal's
  adb from `PATH` again.
- **14.3 and 15.1**: passed, see the results in
  [tablet-test-plan.md](tablet-test-plan.md) (*Release candidate
  0.4.0-rc.2*). *Mettre à jour vers 0.4.0-rc.2*: *tablet updated over
  USB from=30099 to=40002* in 3.5 s; `KioskUpdated` brought back one
  screen only (`.HomeAlias`), `LOCKED`, device owner; the loop ended
  with the 0.3.0 process. From then on: one session (`client=1`) from
  10:55:10Z to the end of the tests, through two sleeps, two kiosk
  exits and two activations; **0 `session superseded`, 0 *keeps
  replacing***, no WARN or ERROR in `padboard.log`. Test-driving note:
  the second click of *Libérer la tablette* sent through UI Automation's
  Invoke never confirmed (the button lost focus between the two
  Invokes, and `@blur` disarms it); two Enter key presses on the
  focused button 1.5 s apart did, as a user's two clicks.
- **14.4**: autostart as in 14.0 (`Run` value, `StartupApproved`
  `02…`); configuration identical to the backup except the logs and
  `updates/` (the 0.4.0-rc.2 APK and its `SHA256SUMS` in place of
  0.3.0's); sound as in 14.0, checked by the tester (no audio action
  run). The
  backup `D:\padboard-backup-0.3.0` is kept until the tester deletes it.
  The tablet is left in kiosk mode.

## 16. Release candidate 0.4.0-rc.3: local network on Android 17, kiosk exit

Same PC and rules as section 13, 0.4.0-rc.2 installed, the SM-T580 on
0.4.0-rc.2 (versionCode 40002) in kiosk mode. rc.3 changes only the
tablet app (#31, #32); the PC side is the same as rc.2.

| Check | Do | Expect |
|---|---|---|
| Update | As 14.1, 0.4.0-rc.2 → 0.4.0-rc.3 | As 14.1 (SHA-256 as published, configuration and `Run` value kept); Bitdefender: nothing |
| Tablet over USB | *Mettre à jour vers 0.4.0-rc.3* in the USB card | *tablet updated over USB from=40002 to=40003*; reconnected; still device owner, `LOCKED`, Padboard in front |
| Tablet over Wi-Fi | Unplug the cable | Reconnected over Wi-Fi within seconds, no question on the tablet |
| SM-T580 | The checks of [tablet-test-plan.md](tablet-test-plan.md), section *Release candidate 0.4.0-rc.3* | As written there |
| No loop | `padboard.log` after the whole section | Never *keeps replacing its own session* |

Then restore the autostart state and the sound as in 14.4.

### 16.1 Results (reported 2026-11-27)

The tablet's power button and touches were simulated with `adb shell
input` (tester away), the PC's window driven through UI Automation; the
installer was started and run by the tester.

- **Before**: 0.4.0-rc.2 installed, *Versions de test* on, Padboard's
  Wi-Fi off (`lanEnabled: false`); autostart on (`Run` value
  `"…\padboard-desktop.exe" --hidden`, `StartupApproved` `02…`); sound
  given by the tester, as in section 15 (Logitech PRO X 100 %, Shure
  MV6 100 %, neither muted). The SM-T580 on 40002 in kiosk mode, one
  screen `.HomeAlias`, `LOCKED`. Padboard quit, both data folders saved
  to `D:\padboard-backup-rc2` (322 files, every SHA-256 checked,
  `SHA256-manifest.txt` inside).
- **Update**: passed. *update available version=0.4.0-rc.3* (launch
  check, then *Rechercher*); *Télécharger*: *installer downloaded and
  checked*, *not started by Padboard* (`no trusted publisher in this
  build`), SHA-256 `835ceb74…7022c3` as published, no
  `Zone.Identifier`; *Quitter Padboard*: *quit from the window*,
  *exited*. Installer double-clicked by the tester: nothing unusual.
  Same folder, uninstall entry 0.4.0-rc.3, configuration identical to
  the backup except the logs and `updates/` (the 0.4.0-rc.3 APK and its
  `SHA256SUMS` in place of rc.2's); `Run` value and `StartupApproved`
  unchanged (*entry refreshed*); *update installed
  version=0.4.0-rc.3*. Bitdefender: no change in quarantine, ATC
  feedback or firewall rules for the whole section.
- **Tablet over USB**: passed. *tablet updated over USB from=40002
  to=40003* 3 s after the click; reconnected 1 s later; device owner,
  `LOCKED`, one screen `.HomeAlias` in front.
- **Tablet over Wi-Fi**: not done (cable to unplug by hand, Padboard's
  Wi-Fi off on this PC); Wi-Fi is checked on a friend's Android 7
  tablet.
- **SM-T580**: passed except the two Wi-Fi lines (not done), see the
  results in [tablet-test-plan.md](tablet-test-plan.md) (*Release
  candidate 0.4.0-rc.3*).
- **No loop**: 0 `session superseded`, 0 *keeps replacing*, no WARN or
  ERROR in `padboard.log` for the whole section.
- **Afterwards**: autostart as before; sound as before, checked by the
  tester (no audio action run). The backup `D:\padboard-backup-rc2` is kept. The tablet
  is left in kiosk mode.
- Test-driving note: two Enter presses meant for *Libérer la tablette*
  were sent while UI Automation reported the button focused but
  Padboard's window was not in front: they went to whichever window
  was (no installer was started, Padboard's state unchanged). The script
  now brings the window forward by its exact title (`AppActivate
  'Padboard'`), sends the second Enter only once the button reads
  *Confirmer : quitter le mode kiosque*, and the screen-off release was
  done again from the start.

## 0.5 session: preparation (sections 17 to 21)

**The build**, without installing it (installing would replace the
installed 0.4): run CI with the installer (GitHub → *Actions* → *CI* →
*Run workflow*, branch `main`, *Also build the Windows installer*; or
`gh workflow run ci.yml --ref main -f installer=true`), download the
`padboard-windows-installer` artefact, and extract
`padboard-desktop.exe` from the installer with 7-Zip (it opens NSIS
installers) into a folder of its own, e.g. `C:\PadboardTest`.

**Test mode**: a separate configuration, never yours
(`%APPDATA%\io.github.hugoambiehl.padboard` is not touched), no tray
icon, its log in `<dir>\app.log`:

```powershell
$env:PADBOARD_TEST_DIR = "$env:TEMP\padboard-test"     # an absolute folder
& C:\PadboardTest\padboard-desktop.exe
```

Add `$env:PADBOARD_TEST_SYSTEM = '1'` when a section needs real
actions, real adb and the USB peer check (17, 18); the configuration
stays in the test folder, but **adb's downloaded copy is shared** with
the installed Padboard
(`%LOCALAPPDATA%\io.github.hugoambiehl.padboard\platform-tools`):
section 17 removes and installs it again (*Installer adb* puts it back).
Quit the installed Padboard first for 17 and 18 (two Padboard managing
the same tablet over adb). In test mode the log is the test folder's `app.log`:
read it wherever a section says `padboard.log`.

**The tablet** for 20: the *Padboard (dev)* build
(`io.github.hugoambiehl.padboard.dev`, beside the real app, never device
owner, out of kiosk mode) connects to the PC's port **47390**; the
installed Padboard and the tablet's real app are not involved:

```powershell
$env:PADBOARD_TEST_DIR = "$env:TEMP\padboard-test-screen"
$env:PADBOARD_PORT = '47390'
$env:PADBOARD_SCREEN_SOURCE = 'screen'
& C:\PadboardTest\padboard-desktop.exe
# in another PowerShell, adb of the installed Padboard:
$adb = "$env:LOCALAPPDATA\io.github.hugoambiehl.padboard\platform-tools\adb.exe"
& $adb reverse tcp:47390 tcp:47390
& $adb shell am start -n io.github.hugoambiehl.padboard.dev/io.github.hugoambiehl.padboard.MainActivity
# afterwards
& $adb shell am force-stop io.github.hugoambiehl.padboard.dev
& $adb reverse --remove tcp:47390
```

In this simulated test mode the PC asks *Second écran* every time
(no USB peer check: never remembered), which is expected.

## 17. 0.5: "Supprimer adb" while our adb runs (#35)

0.4.0-rc.2 refused *Supprimer adb* with *Accès refusé. (os error 5)*
while our `adb.exe` was running (15.2). From 0.5 the removal puts adb on
hold, stops our server and waits for it, then moves the folder aside,
retried for about 5 s.

| Step | Do | Expected |
|---|---|---|
| Busy copy | Padboard's own copy installed, the tablet plugged over USB and connected; in a terminal, keep our copy busy: `…\platform-tools\adb.exe -s <serial> shell sleep 3`, then at once **Supprimer adb** | The folder is gone (no `platform-tools.removing` left either); no error; `padboard.log`: *adb on hold*, *our adb server stopped*, possibly *platform-tools in use, trying again*, then *platform-tools removed*, *adb hold released* |
| Still in use | Install again; start `…\platform-tools\adb.exe -s <serial> shell sleep 30`, then **Supprimer adb** | After about 5 s, the clear message (*adb n’a pas pu être supprimé : un de ses fichiers est encore utilisé…*), not *os error 5*; the folder is still there and whole, and the USB connection comes back; once the command is over, **Supprimer adb** works |
| Another program's server | As in 8.2 (Touch Portal's adb running) | Unchanged: the other server keeps running |
| Back | *Installer adb…* again | Installed without error |

## 18. 0.5: only the adb server may connect to the USB port (#20)

From 0.5 the PC checks, for every connection to the USB port (47321),
which process opened it (`GetExtendedTcpTable`): it must be the one
listening on the adb server's port (5037). Anything else is refused,
logged (*USB connection refused*, with the PID and the program) and shown
in the *Appareils USB* card for 5 minutes. A connection that cannot be
checked is refused too, explained on the PC and on the tablet.

| Step | Do | Expected |
|---|---|---|
| Padboard's adb | Only Padboard's own copy (*Installer adb*), the tablet plugged in | Connected over USB as before; `padboard.log` (debug) *USB connection from the adb server*; nothing in the USB card |
| The SDK's adb | Remove Padboard's copy; choose the SDK's `adb.exe` (Android Studio's `platform-tools`), unplug and plug the tablet back in | Connected over USB |
| Touch Portal running | Touch Portal started first, so its adb 28.0.3 runs the server on 5037 (as in 8.2); then Padboard, tablet plugged in | Connected over USB (the server is Touch Portal's adb, still the one listening on 5037): no refusal |
| Another program | In PowerShell: `$c = New-Object Net.Sockets.TcpClient('127.0.0.1', 47321)` | Refused: the USB card says the connection came from `powershell.exe` (its PID), not from the adb server; `padboard.log` has the same; the tablet stays connected. `$c.Close()` |
| Back | Unplug and plug the tablet back in | Connected over USB; the refusal disappears from the card after 5 minutes |
## 19. 0.5: "Lancer une application" in the library

The library's *Documents* entry became three entries using the same open
action: *Lancer une application*, *Ouvrir un fichier ou un dossier*
(Documents by default), *Ouvrir un site web*.

| Step | Do | Expected |
|---|---|---|
| Pick a program | Drag *Lancer une application* onto an empty cell; in the inspector, **Application…** | The dialog opens in the Start menu's `Programs` folder, filtered on programs and shortcuts (`.exe`, `.lnk`) |
| Suggestion | Pick `Discord.lnk` (or any shortcut) | The target is the shortcut; the button is named after it (*Discord*) with a fitting icon; a label or icon chosen before is kept |
| Run it | **Tester l'action**, then from the tablet | The program starts |
| Site | Drag *Ouvrir un site web*, type `https://example.org`, test | The default browser opens the page |

Microsoft Store apps have no `.exe` to pick: #47 (0.6) lists installed apps instead.

## 20. 0.5: the second screen and touch as mouse (#20)

The tablet shows the PC's **main monitor** (a mirror until the extended
screen, step 4) and its touches move the mouse. Built blind on Linux
(type-checked against Windows, built and unit-tested by CI's Windows
job): this section is its first real run.

Started as in the preparation (test mode on port 47390, the *Padboard
(dev)* tablet app). Add *Second écran* from the library to a button. Note the numbers
of the test folder's `app.log` (lines *second screen stream*: fps, ack; *second
screen touches*; *second screen pointer*) in the results.

| Step | Do | Expected |
|---|---|---|
| Encoder | Start as above | `app.log`: *second screen encoders [H264]* (Windows N without the Media Feature Pack: none, and the button says which package is missing) |
| Question | Press *Second écran* on the tablet | Padboard's window shows *Second écran* « … veut afficher… » (*Refuser* selected); if it stays behind, its taskbar button flashes. *Autoriser* |
| Picture | Look at the tablet | The main monitor, black bars above and below on a 16:9 monitor, the mouse pointer with its real shape (arrow, I-beam…: Windows' own when the capture has it, as in section 22.1, else drawn by Padboard from the shape Windows gives); a video plays smoothly. *second screen stream* fps ≈ 60 while it moves |
| Still screen | Leave the PC still for 10 s | The picture stays (sent again twice a second); no stall |
| Lock and UAC | Win+L then unlock; a UAC prompt | The picture freezes meanwhile, then comes back by itself (`app.log`: *duplication lost, starting it again*) |
| CPU | Task Manager while a video plays | Padboard's CPU % (software encoder and CPU conversion: to note; the GPU path is the next step if it is high) |
| Tap | Tap a button of a window on the tablet | Clicked, where the finger is (check at 100 % and 150 % display scaling) |
| Hold | Hold still ~0.5 s | Right click menu under the finger |
| Drag | Drag a window by its title bar | It follows the finger |
| Two fingers | Two fingers up and down in a long page | It scrolls, the content following the fingers |
| Second monitor | With a monitor left of the main one (negative coordinates) | Touches still land on the main monitor at the right place |
| Elevated window | Tap an administrator window (Task Manager run as admin) | Nothing (Windows refuses input from a normal app to elevated windows: known limit) |
| Stop | *Arrêter* in the header, then in the tray menu; a long press on a volume key | Back to the buttons each time |

## 21. Before any VDD code: its control pipe (#20, step 4)

What `docs/design/second-screen.md` (section 7) needs answered on
Windows before Padboard drives Virtual Display Driver. Install VDD by
hand from its official release (`VirtualDrivers/Virtual-Display-Driver`,
note the version and the file used), as its README says; remove it at
the end (Device Manager, then `pnputil /delete-driver <oem#.inf>`).

A PowerShell helper (one command per connection, UTF-16, message mode):

```powershell
function Send-Vdd([string]$cmd, [switch]$answer) {
  $p = New-Object IO.Pipes.NamedPipeClientStream('.', 'MTTVirtualDisplayPipe', [IO.Pipes.PipeDirection]::InOut)
  $p.Connect(2000); $p.ReadMode = [IO.Pipes.PipeTransmissionMode]::Message
  $b = [Text.Encoding]::Unicode.GetBytes($cmd); $p.Write($b, 0, $b.Length); $p.Flush()
  if ($answer) { $buf = New-Object byte[] 4096; $n = $p.Read($buf, 0, $buf.Length); [Text.Encoding]::Unicode.GetString($buf, 0, $n) }
  $p.Dispose()
}
Send-Vdd 'PING' -answer   # PONG
```

| Step | Do | Expected / to note |
|---|---|---|
| Reachable | `Send-Vdd 'PING' -answer` in a normal (not elevated) PowerShell | `PONG`: no administrator rights needed |
| Off | `Measure-Command { Send-Vdd 'SETDISPLAYCOUNT 0' }`; watch *Settings → Display* and `Get-PnpDevice -Class Monitor` | Does the virtual monitor disappear? How long until it does? Do its windows come back to the main monitor? Or does the driver fail (`MaxMonitorsSupported = 0`)? |
| On | `Measure-Command { Send-Vdd 'SETDISPLAYCOUNT 1' }` | The monitor comes back; time; its resolution (1728×1080 to add to the mode list later) |
| Reload | `Send-Vdd 'RELOAD_DRIVER'` with the monitor on | Unplugged and plugged back, or nothing? (no `IddCxMonitorDeparture` seen in the reload path) |
| ACL | Sysinternals `accesschk.exe -lv \pipe\MTTVirtualDisplayPipe` (or `[System.IO.Directory]::GetAccessControl('\\.\pipe\MTTVirtualDisplayPipe')`) | `Everyone` full access, as read in the source? |
| Other account | `runas /user:<a standard account> powershell`, then `Send-Vdd 'PING' -answer` | Works from another account too (the security note of section 7) |
| Windows 10 and 11 | The steps above on both, Secure Boot on | Same results; the driver installs with Secure Boot |
| Bitdefender | During the install and the pipe commands | Any alert, ATC detection or quarantine (note it exactly) |

If `SETDISPLAYCOUNT` cannot turn the monitor off and on, the fallback
is an administrator prompt at each start of the second screen (never a
scheduled task running elevated). *Since the results below*: it cannot;
detaching the monitor with `SetDisplayConfig` (as *Disconnect this
display* does) is evaluated first (`docs/design/second-screen.md`,
section 7).

### 0.5 session results, sections 17 to 21 (reported 2026-11-28)

Windows 11 Home build 26300, Ryzen 7 5800X (16 threads), RTX 4060
(driver 32.0.16.2140), two LG UltraGear 1920×1080 (DISPLAY1 main at
(0,0), DISPLAY2 at (1920,0), 100 % scaling), a Parsec Virtual Display
Adapter installed (no monitor), Secure Boot on, Bitdefender active.
Build: artefact `padboard-windows-installer` of CI run 46163510597
(`d51d5cf`, before #64), zip SHA-256 `a8425989…e17997` (= GitHub's
digest), `padboard-desktop.exe` (0.5.0-dev) extracted with 7-Zip into
`C:\PadboardTest`, SHA-256 `e724ce74…73fadd`; nothing installed. Test
mode only (`%TEMP%\padboard-test` for 17–19 with
`PADBOARD_TEST_SYSTEM=1`, `%TEMP%\padboard-test-screen` for 20), port
47390; the installed Padboard was not running. No simulated input on
the PC: the tester clicked; adb gestures on the tablet only outside the
second screen. Bitdefender: 0 difference (quarantine, ATC, firewall)
and no alert from the start to the end, VDD included. Sound unchanged
(checked by the tester: Logitech PRO X 100 %, Shure MV6 94 %, nothing
muted; no audio action run).

Before 17: Touch Portal's leftover adb server (28.0.3, both 1.0.41) was
stopped with its own `adb kill-server` (tester's consent); Padboard was
started with a `PATH` without Touch Portal's and WinGet's adb, so it ran
its own copy (37.0.3).

**17. "Supprimer adb" while our adb runs: OK.**

- *Busy copy*: `adb -s <serial> shell sleep 3`, then the click: *adb on
  hold*, *our adb server stopped* (+0.16 s; stopping the server also
  ends the `sleep` client), *platform-tools removed* (+18 ms), *adb hold
  released*; no retry needed, no error, no `platform-tools.removing`.
  Same with `sleep 30`: the client dies with the server, removal in
  0.16 s. So a running adb **command** never keeps the copy busy.
- *Still in use*: reproduced instead with a file handle on `adb.exe`
  without delete sharing for 30 s (`[IO.File]::Open(…, FileShare.Read)`,
  like another tool holding it): 21 tries every 0.25 s over 5.03 s
  (*platform-tools in use, trying again: Accès refusé (os error 5)*),
  then *platform-tools still in use, left whole* (WARN); the card showed
  the clear message (*adb n’a pas pu être supprimé : un de ses fichiers
  est encore utilisé…*), not *os error 5*; the folder stayed whole (13
  files); USB back 8 s later. Once the handle was closed, **Supprimer
  adb** worked (0.17 s).
- *Another program's server*: Touch Portal running, its adb serving
  5037: *adb server started by another program: left running*, removal
  in 15 ms, Touch Portal's server kept running and the tablet even stayed
  connected.
- *Back*: *Installer adb…* each time without error (1.5–2.2 s). At the
  end the shared copy is identical to the one before the session (13
  files, same SHA-256s), the 10 `.exe`/`.dll` with a valid "Google LLC"
  Authenticode signature.
- Seen: the test instance writes its WebView2 data into the installed
  app's `%LOCALAPPDATA%\io.github.hugoambiehl.padboard\EBWebView` (same
  identifier); `%APPDATA%` untouched.

**18. Only the adb server may connect to the USB port: OK** (one check
not reported).

- *Padboard's adb*: *USB connection from the adb server* with its PID;
  card empty.
- *The SDK's adb*: no Android Studio on this PC; WinGet's
  Google.PlatformTools (37.0.3, signed by Google) chosen with *Choisir
  l’emplacement d’adb…*. Same server version, so the running server (our
  copy's) was reused at first; after `kill-server`, Padboard started
  WinGet's adb as the server (PID 28876): connected, no refusal.
- *Touch Portal running*: its adb (PID 31236) owning 5037, Padboard
  started after it: connected, *USB connection from the adb server
  pid=31236*.
- *Another program*: `TcpClient('127.0.0.1', 47390)` (the test port)
  from PowerShell: closed at once, *USB connection refused: not opened by
  the adb server pid=36228 program=…\powershell.exe* (WARN); the card:
  *Connexion au port USB refusée : elle venait de
  C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe (PID 36228),
  pas du serveur adb.* The tablet stayed connected.
- *Back*: unplugged and plugged back: connected over USB. The refusal
  leaving the card after 5 minutes was not reported.
- Found: *Recherche automatique* shows only when the chosen adb is
  missing (`UsbCard.vue`, `v-if="chosenMissing"`): once a location is
  chosen and exists, the UI has no way back to the automatic search
  (here: Padboard's copy chosen by path instead).

**19. "Lancer une application": OK** (reported by the tester: dialog,
suggestion, test, site). A desktop shortcut (`Project Aeternum.lnk`)
became the button (row 3, column 4); pressed from the tablet: *action
executed kind="open"*, the program started.

**20. Second screen and touch as mouse: problems.** Works until the
first lock, then never starts again.

- *Encoder*: no *second screen encoders* line on Windows: it is logged
  on Linux only (`lib.rs`, `cfg(target_os = "linux")`). The Windows path
  is Microsoft's software H.264 MFT (`CLSID_MSH264EncoderMFT`) with CPU
  conversion, H.264 1728×1080 @ 60 asked.
- *Question*: Padboard's window came to the front with *Refuser*
  selected. A question left unanswered was refused after 60 s; *Autoriser*
  took 1.2 s to the capture.
- *Picture*: DISPLAY1, the main monitor, not Parsec (tablet
  screenshots compared), black bars above and below, picture current
  within a few seconds. Capture is output 0 of the default adapter
  (`EnumOutputs(0)`), which happened to be the main monitor here.
- *Still screen*: 3.1–3.8 frames/s in the reports (the 2 repeats a
  second plus small changes), acks p50 20–30 ms, p90 60–64 ms; Padboard
  1.0 % CPU of the PC (16 % of a core).
- *Video* (Big Buck Bunny 1080p 60 fps, VLC full screen on DISPLAY1):
  **14.5–18.8 frames/s** instead of ~60 (reports every 300 frames),
  acks p50 17–56 ms, p90 60 ms, waiting for credit p50 up to 30 ms;
  Padboard **5.0 % of the PC = 80 % of one core**, nearly all on one
  thread. Lag visible on the tablet. To look at: the CPU path (BGRA →
  NV12 + software encoder) on one core, and acks at 60 ms p90 against
  23 ms on Linux (tablet decoding this encoder's stream slower?).
- *Lock*: **the stream ends** instead of coming back. Win+L at 18:45:43:
  *duplication lost, starting it again*, the new duplication refused
  (*Accès refusé 0x80070005*, normal on the lock screen), then the loop
  calls `AcquireNextFrame` on the old, lost duplication again, gets
  *invalid call* (not `DXGI_ERROR_ACCESS_LOST`) and stops (*capture
  failed*, `SourceEnded`): `screen/windows.rs` keeps the lost capture
  when re-creating fails, so any second failure is fatal. It should keep
  retrying until the duplication comes back.
- *After the lock*: **every start fails** 30–35 ms after the capture
  started: *encoding failed: Mémoire tampon insuffisante
  (0xC00D36B1, MF_E_BUFFERTOOSMALL)*, then *stream ended SourceEnded*
  (5 tries, including a new process, a video playing, and answering by
  keyboard without moving the mouse). Not explained; candidate: a first
  frame with only a pointer update (`LastPresentTime == 0`) sets
  `have_picture` while the NV12 picture is still empty, so a 0-byte
  sample goes to the encoder. To log (picture size, `cbSize`) before
  the next run.
- *UAC*, *Tap*, *Hold*, *Drag*, *Two fingers*, *Second monitor* (none
  on the left here; 150 % not tried), *Elevated window*, *Stop*: **not
  done**, blocked by the above.

**21. VDD's control pipe: answered, `SETDISPLAYCOUNT 0` does not turn
the monitor off.**

- Package: latest release **25.7.23** (2025-07-23),
  `VirtualDisplayDriver-x86.Driver.Only.zip`, SHA-256
  `e24210692b442b39af763536330ce78b423f19342b7a7792c26de3944e418b3a`
  (= GitHub's digest). Despite "x86", the x64 driver **24.12.24**
  (`DriverVer 11.30.4.434`), files identical to 25.5.2's
  `Signed-Driver-v24.12.24-x64.zip`. `MttVDD.dll` and `mttvdd.cat`:
  valid Authenticode, signer *SignPath Foundation* (Lewes, Delaware),
  issuer *GlobalSign GCC R45 CodeSigning CA 2020*, DigiCert timestamp.
  Installed by the tester as administrator: `vdd_settings.xml` copied to
  `C:\VirtualDisplayDriver`, `pnputil /add-driver MttVDD.inf /install`
  (`oem142.inf`), then the device with `hdwwiz` (*Disque fourni*):
  `ROOT\DISPLAY\0001`, monitor *VDD by MTT* at (3840,0), **800×600**.
  Secure Boot on: installed without trouble. **Parsec**
  (`ROOT\DISPLAY\0000`) stayed OK throughout.
- *Reachable*: the pipe opens from a normal PowerShell (no
  administrator rights), but it is in **byte mode** (not message) and
  **`PING` gets no answer** (0 bytes, closed) on the published 24.12.24
  build; nor do `IDDCXVERSION`, `GETSETTINGS`, `GETALLGPUS`,
  `GETASSIGNEDGPU`. The `master` source read for section 7 is newer
  than the published driver.
- *Off*: `SETDISPLAYCOUNT 0` (sent in 14 ms) writes `<count>0</count>`
  and reloads: the monitor is gone at +1.6 s but **comes back at
  +2.2 s** (new `DISPLAYn`). It cannot turn the monitor off.
- *On*: `SETDISPLAYCOUNT 1`: gone at +1.1 s, back at +2.1 s, 800×600:
  **1728×1080 is not in the default mode list**; to be written into
  `vdd_settings.xml` at install.
- *Reload*: `RELOAD_DRIVER` really unplugs and plugs the monitor back
  (gone +1.6 s, back +2.2 s, new `DISPLAYn`).
- *ACL*: `O:LSG:LSD:(A;;FA;;;WD)`: Everyone full access, owner
  LocalService, as read in the source.
- *Other account*: not done (the only other accounts are disabled; not
  enabled for this). *Windows 10*: not done (Windows 11 only).
- *Without administrator rights, from Windows itself*: *Settings →
  Display → Disconnect this display* on the virtual monitor detached it
  from the desktop (DISPLAY1 and DISPLAY2 left), the adapter stayed
  installed and OK, the monitor still present for Windows; *Connect*
  brought it back at once as the same `DISPLAY42`, same place, no
  reload. **Padboard could do the same with `SetDisplayConfig` (CCD,
  topology of the virtual path) without any administrator prompt**:
  to be evaluated by the Linux session (instead of the fallback above).
- Removed after the tests: `pnputil /remove-device "ROOT\DISPLAY\0001"`
  and `pnputil /delete-driver oem142.inf /uninstall` (by the tester,
  as administrator). No virtual monitor on the desktop, no `mttvdd` in
  the driver store, no pipe, Parsec and the RTX 4060 OK. Left: the
  non-present monitor entry *Generic Monitor (VDD by MTT)* (as for any
  unplugged monitor) and `C:\VirtualDisplayDriver` (removed by the
  tester).

Afterwards: test instances and the *Padboard (dev)* app stopped,
`adb reverse --remove tcp:47390`, `adb reverse tcp:47321 tcp:47321`
(Touch Portal's `tcp:13145` untouched). The tablet was found out of
kiosk mode at the start of section 20 (`dpm list-owners`: no owners),
not by this session. Left on the PC for the tester to delete:
`D:\padboard-05-tests` (build, logs, screenshots, test video, VDD
packages), `C:\PadboardTest`, `%TEMP%\padboard-test`,
`%TEMP%\padboard-test-screen`, `%TEMP%\padboard-edge`.

## 22. 0.5: the second screen again, GPU path and lock (#20)

Section 20 redone after its fixes (2026-11-29): the device on the card
showing the main monitor, its video processor for the scaling and the
conversion, its own H.264 encoder (NVENC on the RTX 4060), the software
encoder and the CPU conversion as fallbacks; a lost duplication (lock,
UAC, mode change) made again until it works, the last picture repeated
meanwhile; the first frame of a duplication always copied (the
`MF_E_BUFFERTOOSMALL` after a lock). Same preparation as 17 to 21, with
the build of the branch (#64): `gh workflow run ci.yml --ref
feat/screen-by-default -f installer=true`, then the
`padboard-windows-installer` artefact, `padboard-desktop.exe` extracted
with 7-Zip. Test mode on port 47390 with `PADBOARD_SCREEN_SOURCE=screen`
(still needed: simulated test mode has no screen source otherwise), the
*Padboard (dev)* tablet app. Put *Second écran* on a button. Keep the
test folder's `app.log` (all of it: the lines below are what to look at).

| Step | Do | Expected / to note |
|---|---|---|
| Equipment | Start | `app.log`: *second screen encoders* with `gpu="NVIDIA GeForce RTX 4060"`, `gpu_conversion=true`, `hardware=[…]` (NVIDIA's encoder), `software=true`; and *second screen available* |
| Start | Press *Second écran*, *Autoriser* | `app.log`: *duplication started* (mode, format, rotation), *NV12 textures for the encoder*, *encoder ready* (encoder, input / output types, buffer sizes), *Windows capture started* with `conversion="gpu"`, the encoder's name, `hardware=true`; *first picture* (size, format). Any *refused*, *no GPU conversion* or *software encoder takes over*: note it whole |
| Picture | Look at the tablet | DISPLAY1, black bars above and below, the pointer with its real shape (arrow, I-beam…) at its place, once only (22.1: Windows' own; drawn by Padboard on a PC whose capture leaves it out; `app.log` DEBUG *pointer shape* at each change), colours right (no green or pink tint, no washed-out black) |
| Still screen | 10 s without touching the PC | The picture stays; *second screen stream* ≈ 2–4 frames/s |
| Video | Big Buck Bunny 60 fps in VLC full screen on DISPLAY1, 1 min | Smooth on the tablet; *second screen stream* fps ≈ 60, acks p50 / p90; Task Manager: Padboard's CPU (whole PC % and *Détails* → threads if high) and the GPU's *Video Encode* graph |
| Lock | Win+L, wait 10 s, unlock | Picture frozen meanwhile, back by itself within ~1 s of the unlock; `app.log`: *duplication lost*, *screen not back yet* (once, then every 30 s), *screen captured again* (attempts, delay) |
| Start after a lock | Arrêter, start again; then quit the test app, start it again and start the second screen | Works each time (section 20 failed here with `MF_E_BUFFERTOOSMALL`); if any *encoding failed*, the whole line (sizes) and the *encoder ready* line before it |
| UAC | Something that asks for administrator rights (e.g. `Start-Process powershell -Verb RunAs`), *Non* | Frozen while the prompt shows, back after it |
| Mode change | *Settings → Display*: DISPLAY1 to another resolution, then back | The stream goes on at the new size (bars change), *GPU conversion for this monitor size*; touches still land under the finger |
| Tap | Tap a button of a window | Clicked under the finger |
| Hold | Hold still ~0.5 s | Right click menu under the finger |
| Drag | Drag a window by its title bar | It follows the finger |
| Two fingers | Two fingers up and down in a long page | It scrolls, the content following the fingers |
| Elevated window | Task Manager run as administrator, tap it | Nothing (known limit); a normal window clicked again right after |
| Stop | *Arrêter* in the header; again from the tablet with a long press on a volume key | Back to the buttons each time; `app.log` *Windows capture stopped*; Padboard's CPU back near 0 |

### 22.1 Results (reported 2026-11-29)

Build: CI run 46265998218 (`workflow_dispatch`, success), commit
`0312904`, artefact `padboard-windows-installer` (SHA-256 of the zip =
the run's digest), `padboard-desktop.exe` SHA-256
`d0b36278f8e460851e181eb9ff3f970f1cb4805dba75268b817965197ea8525d`,
extracted to `C:\PadboardTest`. Test mode, port 47390,
`PADBOARD_SCREEN_SOURCE=screen`, tablet app *Padboard (dev)* 0.5.0-dev.
DISPLAY1 1920×1080 at 143 Hz, main monitor; DISPLAY2 1920×1080 on its
right; RTX 4060 driver 32.0.16.2140; Parsec's adapter present. Whole
log: `D:\padboard-05-tests\app-section22.log`. Gestures were sent with
`adb shell input` on the tablet, each target checked on a tablet
screenshot first; two-finger gestures by the tester's own fingers (raw
`sendevent` is refused by SELinux on the tablet).

**Everything works, including every start after a lock: no
`0xC00D36B1`, no *encoding failed*, no fallback. Left: the frame rate
of a video (~20 fps).**

- *Equipment*: OK at each of the 3 launches: *second screen encoders*
  `gpu="NVIDIA GeForce RTX 4060" gpu_conversion=true hardware=["NVIDIA
  H.264 Encoder MFT"] software=true`, *NV12 textures for the encoder*
  `bind=1056`, *second screen available* `mirror=true encoders=[H264]`.
- *Start*: OK. *Autoriser* → *duplication started* 0.15 s later
  (`monitor=(0, 0, 1920, 1080)`, `format=87`, `rotation=1`), *encoder
  ready* 0.1 s later (`input="NV12 1728x1080 @ 60/1"`, `output="H264
  1728x1080 @ 60/1"`, sizes 0, `output_flags=259`), *Windows capture
  started* `conversion="gpu" encoder="NVIDIA H.264 Encoder MFT"
  hardware=true`, *first picture* 1920×1080, stream started 0.15 s
  later. No *refused* (except two questions left unanswered 60 s),
  *no GPU conversion* or *software encoder takes over*.
- *Picture*: OK: DISPLAY1, black bars above and below, colours right.
  The pointer shows as **Windows' own pointer** (arrow, I-beam, busy
  circle) at its place, not as a white dot: to check whether the dot
  is still drawn (none seen on the screenshots).
- *Still screen*: **4.0 frames/s** with Notepad still (10–11 while the
  terminal on DISPLAY1 was redrawing); Padboard 0.08 % of the PC.
- *Video* (Big Buck Bunny 1080p 60 fps, VLC full screen on DISPLAY1,
  no sound, 1 min): picture right but **19.9–23.1 frames/s** instead of
  ~60 (reports every ~15 s), acks p50 18.4–19.1 ms, p90 25.8–27.8 ms,
  waiting for credit p50 0.1 ms. Padboard **0.14 % of the PC** (no
  thread above 0.7 % of a core; section 20: 80 % of a core).
  GPU *Video Encode* (performance counter, the Task Manager graph's
  source): 10–13 %, mean 11.5 %. Neither CPU nor encoder is the limit;
  the tablet decoded 57–60 fps on Linux. Candidate: `run`
  (`screen/windows/mod.rs`) waits up to a frame time in
  `AcquireNextFrame` before checking for a credit, after the stream
  already waited for the tablet's ack, so one frame per ack + up to a
  frame + encoding. To look at with timestamps.
- *Lock* (`LockWorkStation` at 17:00:34Z, unlocked by the tester at
  ~17:01:00Z): *duplication lost* 0.09 s later (`0x887A0026`), *screen
  not back yet* (`input desktop: 0x80070005`), then **captured again
  after 0.7 s on the lock screen itself**: the tablet showed the lock
  screen's picture (not a frozen one). Lost again at 17:00:38 (probably
  the sign-in prompt), *screen captured again* `attempts=24
  after_ms=21510` at 17:01:00.299Z, i.e. **within ~1 s of the unlock**,
  stream going on.
- *Start after a lock*: **OK, both**. Stopped (volume key), started
  again in the same app: *encoder ready*, `hardware=true`, stream
  started. Test app quit and started again, then started: same lines.
  No *encoding failed*.
- *UAC* (`Start-Process notepad -Verb RunAs`, answered *Oui*): lost
  0.3 s after the prompt showed, captured again 0.1 s after the answer
  (`attempts=5 after_ms=2502`).
- *Mode change*: 1920×1080 → 1600×900: captured again in 155 ms at
  1600×900, *GPU conversion for this monitor size size=(1600, 900)*,
  stream going on, touches under the finger (tester). Back to
  1920×1080: 116 ms, *size=(1920, 1080)*; a later refresh rate change
  (by the tester, to 179 Hz) 107–147 ms. A tap right after landed under
  the finger.
- *Tap*: left click under the finger (Notepad caret at the line
  touched, *Ln 10* then *Ln 32*). *Hold* (0.9 s): Notepad's right-click
  menu under the finger. *Drag*: text selected from line 13 to 16
  (Notepad maximized: no title bar drag on a normal window). *Two
  fingers* (tester): scrolls, the content following the fingers;
  *second screen touches* tablet p50 12–13 ms, p90 15–29 ms.
- *Elevated window* (the administrator Notepad of the UAC step):
  dragging its title bar did nothing (known limit), nothing logged; a
  normal window clicked right after.
- *Stop*: long press on the tablet's volume key: *stopped by the tablet
  reason=User*, *Windows capture stopped*, back to the buttons, CPU
  0.01 %. *Arrêter* in the header: *stopped on the PC*, *Windows
  capture stopped*, CPU 0.00 % (a DEBUG *hardware encoder events ended
  0xC00D3E85*, shutdown, expected).

Afterwards: test app and VLC stopped, `adb reverse --remove
tcp:47390`, `adb reverse tcp:47321 tcp:47321`, no Bitdefender change
(quarantine, ATC, firewall rules). Left on the PC for the tester to
delete: `D:\padboard-05-tests` (installer, `s22-setup`, test video,
tablet screenshots `s22-*.png`, `essai-defilement.txt`,
`app-section22.log`), `C:\PadboardTest`, `%TEMP%\padboard-test-s22`;
the branch `feat/screen-by-default` checked out in `D:\dev\Padboard`.

## 23. 0.5: the video frame rate on Windows (#20)

Section 22.1 left one problem: a 60 fps video gave 20–23 frames/s,
with Padboard's CPU and the GPU's encoder nearly idle. The build of the
branch now logs, every second at DEBUG, where the time goes (*second
screen pace*), and its capture loop waits for a credit instead of the
next screen update when a picture is held back (suspected cause). Two
test knobs compare: `PADBOARD_SCREEN_PACING=frame` (the section 22
loop) and `PADBOARD_SCREEN_AHEAD=N` (pictures in the encoder ahead of
the stream, 2 by default). Only the video; about 10 minutes.

Same preparation as 22 (the new `padboard-windows-installer` artefact,
`padboard-desktop.exe` extracted with 7-Zip, test mode on port 47390,
`PADBOARD_SCREEN_SOURCE=screen`, *Padboard (dev)* on the tablet). Big
Buck Bunny 60 fps in VLC full screen on DISPLAY1, no sound. Each run:
start the test app with the variables of the row, start the second
screen, play 30 s, stop it with *Arrêter*, quit the test app, and copy
the test folder's `app.log` under the run's name (in test mode `app.log`
grows across launches, never started afresh: tell the runs apart by
time, or delete it before each run).

| Run | Variables | Keep |
|---|---|---|
| A | (none) | `app-23A.log`: *Windows capture started* (`ahead=2 pacing="credit"`), *second screen stream* fps, the *second screen pace* lines |
| B | `PADBOARD_SCREEN_PACING=frame` | `app-23B.log` (the section 22 loop: same numbers as 22.1 expected) |
| C | `PADBOARD_SCREEN_AHEAD=4` | `app-23C.log`, only if A stays below ~55 fps |
| D | (none), VLC in a window instead of full screen | `app-23D.log`, only if A stays below ~55 fps (full screen video may skip the desktop's composition) |

Reading a *second screen pace* line (one second): `pictures` = new
pictures Desktop Duplication gave (`accumulated`: screen updates Windows
made meanwhile; more than `pictures` = updates merged), `timeouts` =
waits with nothing new; `encoded`, `convert_avg_ms`, `encode_avg_ms`;
`skipped_no_credit` / `skipped_encoder_busy` = pictures replaced before
they could be encoded, and why; `credit_late` / `credit_late_avg_ms` =
how long a credit given back sat unused (the suspected cause: high in B,
~0 in A); `encoder_latency_avg_ms` / `max` = the hardware encoder's
input → output; `taken`, `stream_gap_ms` (the stream sending, then
waiting for the tablet's acks), `stream_starved_ms` (the stream waiting
for an encoded frame). Note in the results the fps of each run and a
typical pace line.

### 23.1 Results

Run on 2026-11-30 on the PC of section 22 (Windows 11 Home 26300, RTX
4060, DISPLAY1 1920×1080 at 179 Hz), CI run 46383291133 (commit
`9e98241`, artefact zip SHA-256 `8621143297d3…a46da78a` = the run's
digest), test mode as in 22, *Padboard (dev)* on the SM-T580 over USB.
Encoders: NVENC (`NVIDIA H.264 Encoder MFT`), GPU conversion, stream
1728×1080 at 60 fps. Big Buck Bunny 1080p 60 fps in VLC full screen on
DISPLAY1, no sound, ~40 s measured per run (from 5 s after VLC
started).

| | A (default) | B (`PACING=frame`) |
|---|---|---|
| *capture started* | `ahead=2 pacing="credit"` | `ahead=2 pacing="frame"` |
| fps (frames taken by the stream) | **60.0** (stream lines 59.7–60.0) | **13.6** (stream lines 14.1–16.0) |
| AcquireNextFrame pictures / s | 60.4 (59–62) | 61.4 (60–64) |
| AcquireNextFrame timeouts / s | 2.4 (0–4) | 3.1 (0–5) |
| AccumulatedFrames / s | 60.4 (always 1 per picture) | 61.4 (always 1 per picture) |
| encoded / s | 60.4 | 13.8 (7–18) |
| skipped_encoder_busy / s | 0 | **47.7** (43–55) |
| skipped_no_credit / s | 0.0 (1 in 41 s) | 0 |
| credit_late / s (avg ms) | 0.1 (0.0 ms) | **0** (0.0 ms) |
| convert_avg_ms / encode_avg_ms | 0.0 / 0.2 | 0.0 / 0.2 |
| encoder latency avg (max) | 16.6 ms (17.3, 32.8 once) | **67 ms** (47–100; max 100–284) |
| stream_gap_ms / stream_starved_ms per s | 171 / 837 | 4 / 1005 |
| tablet ack p50 / p90 | 18.5–19.0 / 19.6–20.2 ms | 16.9–21.5 / 22.9–24.1 ms |

Typical lines: A `acquired=61 pictures=61 accumulated=61 timeouts=2
encoded=61 skipped_no_credit=0 skipped_encoder_busy=0 credit_late=0
encoder_latency_avg_ms="16.6" encoder_latency_max_ms="16.9" taken=60
stream_gap_ms="195.2" stream_starved_ms="804.8"`; B `acquired=62
pictures=62 accumulated=62 timeouts=4 encoded=16
skipped_encoder_busy=47 credit_late=0 encoder_latency_avg_ms="58.3"
encoder_latency_max_ms="150.0" taken=16 stream_gap_ms="1.1"
stream_starved_ms="1032.1"`.

**A reaches 60 fps: C and D not run.** Analysis:

- The screen is not the limit: Desktop Duplication gives a new picture
  ~60 times a second in both runs (one screen update each,
  `AccumulatedFrames` = 1, nothing merged), full screen video included.
  Conversion and encoding calls cost nothing (0.0 / 0.2 ms).
- In B, what holds pictures back is **the encoder, not the credits**:
  `credit_late` is 0 and every lost picture is `skipped_encoder_busy`
  (~48 of 62 a second). The section 22 loop checks the hardware MFT's
  input request only after `AcquireNextFrame` returns, so a request
  that arrives during that wait sits there; meanwhile the next pictures
  replace the held one.
- The encoder latency follows the input rate: 16.6 ms in A (= one frame
  at 60 fps), 67 ms in B (≈ 1000 / 13.8 = 72 ms between inputs). The
  NVIDIA MFT gives frame N out when frame N+1 goes in, so feeding it
  late also delays every output, and the stream (`stream_starved` ~1 s
  in each second in B) waits for it: a loop that feeds itself.
- The change of the build (wait on what holds the picture, woken by
  the credit **and** the encoder's request, then take the newest
  picture) removes it: no picture lost to a busy encoder in A, the
  stream fed every frame. The suspected cause written above (a credit
  sitting unused) was not what B showed; the same fix covers the
  encoder's request.
- Not checked: `PADBOARD_SCREEN_AHEAD=4` (C), VLC windowed (D), another
  GPU (Intel / AMD MFTs may hold different numbers of frames).

Note: `app.log` is **not** started afresh at each launch in test mode
(appended): `app-23A.log` holds two earlier launches of the preparation
and A; `app-23B.log` holds the same plus B. Runs are told apart by
time: A 10:27:18–10:31:27Z, B 10:50:11–10:52:18Z.

Also seen: the first tap after a few minutes only wakes the tablet's
screensaver (the waking touch is consumed, by design); a second tap
starts the second screen. The consent once expired after 60 s (tester
away): *second screen refused on the PC*, as intended.

Afterwards: test app and VLC stopped, `adb reverse --remove
tcp:47390`, `adb reverse tcp:47321 tcp:47321`, `svc power stayon false`
(set to `usb` during the test, the tablet dozing while out of kiosk
mode), no Bitdefender change. Left on the PC for the tester to delete:
`D:\padboard-05-tests` (installer zip, `s23-setup`, test video,
`s23-*.png`, `app-23A.log`, `app-23B.log`), `C:\PadboardTest`,
`%TEMP%\padboard-test-s23`.

## 24. Release candidate 0.5.0-rc.1 installed: update from 0.4.0, second screen in kiosk mode (Bitdefender active)

The published rc.1 (pre-release `v0.5.0-rc.1`), not a CI artefact, on
the PC of sections 22 and 23, Bitdefender active with no exception for
Padboard. 0.4.0 installed, the SM-T580 on 0.4.0 (versionCode 40099), out
of kiosk mode since the 0.5 sessions. Sections 17 to 23 ran in test
mode: here the same features run in the installed app, with your
configuration, the tablet's real app and kiosk mode. The *Padboard
(dev)* app is uninstalled in 24.2 and never started before (no `adb
reverse` of 47390). About 1 h 30.

### 24.0 Before starting

- In 0.4.0: *Versions de test* **on**.
- Note the autostart state (`Run` value, `StartupApproved`, *Démarrage*
  card) and the sound (playback and recording devices, volumes, mute), to
  restore them in 24.7.
- Quit Padboard and save both data folders, as in 13.0 (e.g. to
  `D:\padboard-backup-0.4.0`).
- Start 0.4.0 again; the tablet plugged in over USB and connected.

### 24.1 0.4.0 → 0.5.0-rc.1

| Check | Do | Expect |
|---|---|---|
| Update | *Rechercher*, *Télécharger*, *Quitter Padboard*, run the file | `padboard.log`: *update available version=0.5.0-rc.1*, *installer downloaded and checked*, not started by Padboard (the Explorer shows the file); SHA-256 `0961cb3af1e8c9b655c694a1cada40ce467b3b75b405228bbabd473d22b93596`; no folder page; configuration and `Run` value kept; one entry in *Settings → Apps* (0.5.0-rc.1) |
| First launch | Start it, watch 5 min | *second screen encoders [H264]*; the library shows *Second écran*, *Lancer une application*, *Ouvrir un fichier ou un dossier*, *Ouvrir un site web*; the tablet connects over USB (*USB connection from the adb server* at DEBUG, nothing refused in the USB card) |
| Bitdefender | Whole section 24 | No detection, no quarantine, no ATC feedback |

### 24.2 SM-T580: update, then kiosk mode back on

| Check | Do | Expect |
|---|---|---|
| Dev app | `& $adb uninstall io.github.hugoambiehl.padboard.dev` (adb of the installed Padboard, as in the 0.5 preparation; it is never device owner, so nothing to clear first) | `Success`; `& $adb shell pm list packages padboard` lists only `io.github.hugoambiehl.padboard` |
| Update | *Mettre à jour vers 0.5.0-rc.1* in the USB card | *updating a USB tablet*, then *tablet updated over USB* from 40099 to 50001; reconnected over USB |
| Kiosk on | *Activer le mode kiosque* | Device owner (`adb shell dpm list-owners`), lock task `LOCKED`, Padboard in front; *kiosk mode enabled* |

From here the tablet stays in kiosk mode.

### 24.3 The second screen over USB, kiosk mode

Put *Second écran* on a button if your profile has none. Note the
*second screen stream* lines (fps, ack, wait) in the results.

| Check | Do | Expect |
|---|---|---|
| Question | Press *Second écran* (this tablet was never allowed in your configuration) | Padboard's window asks *Second écran* (*Refuser* selected; its taskbar button flashes if it stays behind). *Refuser*: the tablet says it was refused. Again, *Autoriser*: it starts |
| Remembered | Leave (volume key held), press again | No question: USB is checked (adb server), so the answer is kept; the tablet is listed in *Connexions* → *Second écran autorisé* |
| Picture | A 60 fps video on the main monitor | Smooth; *second screen stream* fps ≈ 60; GPU path as in 22.1 (no *on the CPU*, no software encoder) |
| Pointer (d330b66, first run on Windows) | Move the pointer over the desktop, a text field (I-beam), a window edge (resize arrows); hide it (type in a text field) | The pointer **once only**, with its real shape, at its place; *pointer shape* at DEBUG (kind, size, hotspot, `used`) at each change. Twice (Windows' own and a drawn one) = Padboard draws over a capture that already has it: note the *pointer shape* lines and take a photo of the tablet |
| Touches | Tap, hold ~0.5 s, drag a window, two fingers in a long page | Click; context menu; the window follows; it scrolls |
| Lock | Win+L, unlock | The picture freezes, then comes back (*duplication lost, starting it again*) |
| Kiosk corner | Hold the bottom-left corner 5 s | The kiosk exit confirmation shows, nothing clicked or held on the PC; *Annuler* |
| Screensaver | No touch for longer than the screensaver's delay | Never dimmed; after leaving, the screensaver comes after its delay |
| Volume keys | Short press; then hold ~1 s | Short: nothing (no panel, no volume change). Held: back to the grid, no volume panel. On the grid, a volume key changes the volume as usual |
| Stop from the PC | *Arrêter* in the header, then in the tray menu | Back to the grid each time |
| Forget | *Retirer* in *Second écran autorisé*, press *Second écran* | Asked again; *Autoriser* |

### 24.4 The second screen over Wi-Fi (skip if the tablet is not paired over Wi-Fi with this PC)

| Check | Do | Expect |
|---|---|---|
| Start | Unplug the USB cable (the tablet goes over to Wi-Fi), press *Second écran* | No question (allowed again at the end of 24.3: the answer belongs to the device, and a paired Wi-Fi session is verified too); the picture starts; *second screen: Wi-Fi bitrate* kbps=8000 |
| Steps | Play the video; if the picture stutters, walk away from the router | *Wi-Fi bitrate changed* down (8000 → 5000 → 3000) after lossy seconds, back up after clean ones; note the lines |
| Back to USB | Plug the cable back in during the stream | The stream ends or carries on without a freeze longer than a few seconds; note which; the buttons work over USB |

### 24.5 USB port, library, adb

| Check | Do | Expect |
|---|---|---|
| Another program | PowerShell: `$c = New-Object Net.Sockets.TcpClient('127.0.0.1', 47321)` | Refused: the USB card names `powershell.exe` and its PID, *USB connection refused: not opened by the adb server*; the tablet stays connected. `$c.Close()` |
| Lancer une application | As 19: *Application…*, a `.lnk`, *Tester l'action*, then from the tablet | The program starts |
| Supprimer adb (only if Padboard's own copy is in use) | As 17, *Busy copy* | Removed without error; *Installer adb…* puts it back |

### 24.6 Tray and startup

| Check | Do | Expect |
|---|---|---|
| Tray by hand | Close the window → (explanation, first time only) → the icon stays, the tablet keeps working → *Ouvrir Padboard* → close again → *Quitter Padboard* in the tray menu | As in `docs/releasing.md`'s checklist; Padboard exits |
| Startup | If autostart was on: sign out and back in | Padboard starts hidden, the tablet connects |

### 24.7 Afterwards

Restore the autostart state and the sound noted in 24.0, compare the
configuration with the backup of 24.0 (expected differences:
`update-pending.json`, `screen-devices.json`), leave rc.1 installed, the tablet in kiosk
mode and Bitdefender on. Send the report (a table per subsection, the
exact texts shown where they differ, Bitdefender's events) with
`padboard.log` and `padboard.log.1`.

### 24.8 Results (2026-12-01, Windows 11 26300, remote session)

Run from main ffad4ac with the published pre-release `v0.5.0-rc.1`
(published 08:12 UTC). Hugo was **remote**: one LG at 1920×1080, 60 Hz,
primary (his remote access imposes 60 Hz), the other LG inactive. What
needs him in front of the PC is marked **tonight**. Times are local
(UTC+1). Driving: the tablet by adb (Padboard's own adb), Padboard's
window by UI Automation (Invoke on its own buttons, found by name, with
a PC capture before and after, allowed by Hugo during the session);
never simulated keys or mouse. Bitdefender active, no exception, no
detection, no quarantine, no notification during the whole section
(quarantine folder unchanged since the 08:26 boot rewrite of
`cache.db`).

**24.0**: Padboard 0.4.0 running (`D:\Programme Files\Padboard`),
*Versions de test* on (`prereleases=true`); autostart on (`Run` value
`"…\padboard-desktop.exe" --hidden`, `StartupApproved` `02…`). Sound
read by Hugo (it cannot be read without compiled code): PRO X 100 %,
MV6 94 %, nothing muted. The tablet:
0.4.0 (40099), not in kiosk mode, *Padboard (dev)* still installed,
`adb reverse` 47321 in place. Release files downloaded with `gh`
(`D:\padboard-rc1\release`): installer SHA-256
`0961cb3af1e8c9b655c694a1cada40ce467b3b75b405228bbabd473d22b93596`,
every `SHA256SUMS` line matches. Hugo quit Padboard from the tray;
`%APPDATA%\io.github.hugoambiehl.padboard` copied to
`D:\padboard-backup-0.4.0` (11 files, every SHA-256 equal to the
source). `%LOCALAPPDATA%` (adb copy, WebView2 data) was not saved: only
the roaming folder was allowed. Padboard 0.4.0 started again; it used
**Touch Portal's adb** (first in `PATH`), which stays true for the
whole section (the session's environment).

**24.1 0.4.0 → 0.5.0-rc.1**

| Check | Result |
|---|---|
| Update | **OK.** *update available version=0.5.0-rc.1* (09:32:22), *installer downloaded and checked* (09:37:13, `D:\Téléchargements\Padboard_0.5.0-rc.1_x64-setup.exe`, SHA-256 as expected), *the installer is not started by Padboard why="no trusted publisher in this build"*. Hugo ran it: no folder page, nothing reported by SmartScreen or Bitdefender. One *Padboard 0.5.0-rc.1* entry, same folder; `Run` value kept; configuration kept (only `screen-devices.json` added at first launch). No `update-pending.json` left after the install |
| First launch | **OK.** 09:37:56: *update installed version=0.5.0-rc.1*, *second screen encoders gpu="NVIDIA GeForce RTX 4060" gpu_conversion=true hardware=["NVIDIA H.264 Encoder MFT"] software=true*, *second screen available source="screen" mirror=true encoders=[H264]*; *USB connection from the adb server* (DEBUG) then *tablet connected* over USB. Library (Hugo): *Second écran*, *Lancer une application*, *Ouvrir un fichier ou un dossier*, *Ouvrir un site web* present; nothing refused in the USB card |
| Bitdefender | **OK**: nothing for the whole section |
| Chrome | **OK.** The installer downloaded by Hugo from the release page with Chrome: no warning, downloaded normally. The block seen during section 26 only concerned the CI artefact's zip |

**24.2 SM-T580**

| Check | Result |
|---|---|
| Dev app | **OK.** `Success`; only `io.github.hugoambiehl.padboard` left |
| Update | **OK.** *updating a USB tablet* (09:54:14), *tablet APK downloaded and checked*, *tablet updated over USB from=40099 to=50001* (09:54:17, 3.3 s); reconnected over USB |
| Kiosk on | **OK.** *kiosk mode enabled* (09:54:22); `dpm list-owners`: `KioskAdmin,DeviceOwner,Affiliated`; lock task `LOCKED`, `HomeAlias` in front |

**24.3 The second screen over USB, kiosk mode** (*Second écran* put by
Hugo on a new page 2 of his profile)

| Check | Result |
|---|---|
| Question | **OK, one problem.** Padboard's window came forward and its taskbar button flashed (Hugo). *Refuser* (10:01:12 and 10:02:33, `allow=false`): the tablet shows a red banner **« L'action a échoué sur le PC. »** (capture 10:02:34): generic, it does not say the PC refused. Unanswered (10:03:04): refused alone after 60 s (10:04:04). *Autoriser* (10:04:36): starts. Note: at the first press (09:57:39) Hugo answered *Autoriser* by mistake, and his first *Retirer* did not register (no *device no longer allowed*, file unchanged); his second did (10:00:34) |
| Remembered | **OK.** Left by a long press on volume down through adb (10:04:48, *stopped by the tablet reason=User*), pressed again: started at 10:04:57 without a question (`remembered=true` for a USB session); listed in *Second écran autorisé* (« Autorisé le 1 déc., 10:04 ») |
| Picture | **OK.** A local 60 fps animation (browser at 60 fps) in a window: *second screen stream* fps 60.0 in every 5 s window from 10:07:17 to 10:09:42, ack p50 17.8–18.6 ms, p90 18.7–19.5 ms, wait p50 0.1 ms; pace: 60–61 acquired, encoded and taken per second, `skipped_no_credit=0`. GPU path (*conversion="gpu"*, *NVIDIA H.264 Encoder MFT*, `hardware=true`), never *on the CPU* nor the software encoder. 1728×1080 @ 60. Seen: three windows above 60 when motion starts after a quiet period (78.4, 79.6, 88.7 fps; one pace second with `acquired=115 encoded=87`): bursts over short windows, not a visible problem |
| Pointer | **Tonight.** Hugo's remote access hides the cursor. The tablet captures show one pointer (the busy cursor once, at its place), and *pointer shape* lines (kind 1, 2, 4, `used=true`) at each change; text field, window edge and hidden pointer not checked |
| Touches | **Tonight** (gestures on the picture would be real clicks on the desktop) |
| Lock | **OK.** `LockWorkStation` (10:10:10): *duplication lost* (0x887A0026), *screen not back yet (lock screen, UAC?)* (input desktop: access denied), *screen captured again attempts=3 after_ms=702*: the tablet shows the Windows lock screen (not frozen). Unlock (≈10:10:22): lost again, back after 3503 ms, the desktop again |
| Kiosk corner | **Partly.** A tap at (20, 1180) during the stream (10:05:22): nothing on the PC (pointer (162, 799) before and after, same desktop), the stream carried on. The 5 s hold with a finger: **tonight** |
| Screensaver | **OK.** Delay 10 min (read in the UI). Stream untouched from 10:24:58: at 10:35:31 still the PC picture at full brightness, `mWakefulness=Awake`. After leaving (last touch 10:38:05): grid at 10:47:45, screensaver (clock 10:48, « Mardi 1 décembre ») at 10:48:35 |
| Volume keys | **Partly.** Injected short press (`input keyevent KEYCODE_VOLUME_DOWN`, 10:10:48): no panel, music volume unchanged (8), the stream carried on. Injected long press: back to the grid. Real keys and the volume on the grid: **tonight** |
| Stop from the PC | **OK.** Header *Arrêter* (10:12:07) and tray menu *Arrêter* (10:24:14, clicked by Hugo: the tray icon lives in Explorer's XAML island, which .NET UI Automation cannot see): *second screen stopped on the PC*, back to the grid each time |
| Forget | **OK.** *Retirer* (UIA, 10:24:40): *device no longer allowed*; press: asked again (« « SM-T580 » (USB) veut afficher un second écran de ce PC. Il verra tout ce qui s'affiche sur cet écran. »); *Autoriser* (UIA, 10:24:58): started 0.34 s later |

At one stop (10:37:56, long press on the tablet) the encoder logged
`WARN … hardware encoder output failed error=Défaillance irrémédiable
(0x8000FFFF)` instead of the usual DEBUG *hardware encoder events ended
(0xC00D3E85)*; nothing visible, the next stream started normally.

**24.4 Wi-Fi**: **skipped**, the tablet is not paired over Wi-Fi with
this PC (« Aucune tablette associée en Wi-Fi »).

**24.5**

| Check | Result |
|---|---|
| Another program | **OK.** `TcpClient('127.0.0.1', 47321)` from PowerShell PID 5000 (10:25:08): connected then closed by the PC (0 bytes); `WARN … USB connection refused: not opened by the adb server … pid=Some(5000) … program=…\powershell.exe`; the card: « Connexion au port USB refusée : elle venait de C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe (PID 5000), pas du serveur adb. »; the tablet stayed connected |
| Lancer une application | **OK.** Button put by Hugo (page 2, row 1, col 2) on `D:\Programme Files\Wiztree\WizTree\WizTree64.exe` (an `.exe`, not a `.lnk`). *Tester l'action* (UIA, 10:37:47): WizTree64 started (no UAC); from the tablet (10:38:05): *action executed kind="open"*, a second WizTree64 started |
| Supprimer adb | **Skipped**: Padboard used Touch Portal's adb, not its own copy |

**24.6 Tray and startup**

| Check | Result |
|---|---|
| Tray by hand | **OK.** Window closed (UIA `WindowPattern.Close`, 10:38:24): *window hidden in the tray*, process and tablet kept, no explanation (already shown in earlier versions). *Ouvrir Padboard* in the tray menu (Hugo), closed again (10:52:23), *Quitter Padboard* in the tray menu (Hugo, 11:00:04): *quit from the tray*, *exited*, no process left |
| Startup | **OK.** Signed out (`shutdown /l`, 11:19:32) and back in (Hugo, remote): `"…\padboard-desktop.exe" --hidden` started at 11:21:57, *started hidden in the tray*, no window; *tablet connected* over USB at 11:22:08 |

**24.7 Afterwards**: autostart unchanged (`Run` value and
`StartupApproved` `02…` as in 24.0); sound checked by Hugo: playback
Logitech PRO X 100 %, recording Shure MV6 94 %, nothing muted, as in
24.0. Configuration compared with the
backup by file names and sizes only (Hugo's configuration is not
read): `profiles.json` changed (Hugo's page 2), `screen-devices.json`
added, `updates\` now holds the 0.5.0-rc.1 APK and its sums instead of
0.4.0's, the logs; no `update-pending.json`. rc.1 left installed, the
tablet in kiosk mode on the real app (`LOCKED`, device owner), `adb
reverse tcp:47321 tcp:47321` in place, Bitdefender on. Logs in
`D:\padboard-rc1` (`padboard.log.1` = the rc.1 session, 1 055 419
bytes; `padboard.log` = after the sign-in).

**Tonight (Hugo on site)**: the pointer's shapes (text field, window
edge, hidden) and a doubled pointer; touches (tap, hold, drag, two
fingers); the kiosk corner held 5 s with a finger during the stream; the
real volume keys (short, held, and on the grid); the picture with both
LGs at their own rates (179.96 / 143.98 Hz); a second look at the
refusal message on the tablet.

**To fix**: the tablet's message when the PC refuses the second screen
(today the generic « L'action a échoué sur le PC. »: say that the PC
refused, and what to do).

**Tonight, done (2026-12-01 evening, Hugo on site, both LGs at 179.96
/ 143.98 Hz)**, after section 27, with the installed rc.1 started again
(mirror, `remembered=true`: no question) and the tablet on the real
rc.1 in kiosk mode. Times local.

| Check | Result |
|---|---|
| Pointer | **OK** (Hugo, watching the tablet): I-beam over a text field, resize arrows on a window edge, pointer hidden while typing (hidden on the tablet too), one pointer all along, never two. rc.1 does not log the shapes (no *pointer shape* line in `padboard.log`) |
| Touches | **OK** (Hugo's finger on the picture): tap = left click, hold = right click (context menu), drag, two fingers = scroll |
| Kiosk corner | **OK**, but held through adb, not with a finger (Hugo asked for it): `input swipe 25 1175 25 1175 5600` during the stream (22:40:48–22:40:54, in the letterbox below the picture): the confirmation (« Quitter le mode kiosque ? », red button armed after 2 s) over the stream, nothing on the PC (captures before and after). *Quitter le mode kiosque* tapped (22:41:10): tablet `leaving kiosk mode, asked by: hidden gesture on the tablet`, `Device owner removed`, the app reopened as itself on page 1; PC `the tablet left kiosk mode by=Gesture seconds_ago=0` (22:41:10); `dpm list-owners`: no owners. The stream ended with it: the reopened app's stream connection was refused (`WARN stream connection refused: no valid ticket`), then `stopped by the tablet reason=StreamFailed`. Kiosk mode back from the USB card's *Activer le mode kiosque* (Hugo, 22:43:14, `kiosk mode enabled`): device owner, `HomeAlias` in front, `LOCKED` |
| Volume keys | **OK** (Hugo, real keys). On the grid: Android's volume panel for both keys, nothing else. During the stream: short press (22:54:56, 120 ms) the picture stays; long press (22:55:06, 960 ms) leaves: `second screen stopped by the tablet reason=User` (22:55:07) and the grid comes back |
| Two LGs at their rates | **OK**: see section 27, *Frame rate in mirror* (main LG at 179.96 Hz: never above 60 fps) |
| Refusal message | Not looked at again with the installed rc.1; with the rc.1 tablet and an rc.2 PC (section 27) there is no banner at all, the dedicated text is for rc.2 on both sides |

## 25. Before any VDD code: attach and detach with SetDisplayConfig (#20, step 4)

Step 0 of the extended screen's plan (`docs/design/second-screen.md`,
section 7, *Plan for 0.5.0-rc.2*). Can a **standard, not elevated**
process take Virtual Display Driver's monitor out of the desktop and
bring it back, as *Settings → Display → Disconnect this display* did in
section 21? Padboard's code depends on the answer. Otherwise Padboard
will ask for administrator rights at each start of the extended screen.
About 30 minutes, reboots included.

**Preparation.**
1. Install VDD by hand as in section 21, from the same release
   (25.7.23, `VirtualDisplayDriver-x86.Driver.Only.zip`, SHA-256
   `e24210692b44…e418b3a`).
2. **Before** installing, add 1728×1080 at 60 Hz to
   `C:\VirtualDisplayDriver\vdd_settings.xml`: copy one `<resolution>`
   entry of its `<resolutions>` list and set the width, height and
   refresh rate. The published driver starts at 800×600 otherwise.
3. Leave Parsec as it is.
4. Copy `scripts\windows\vdd-ccd-probe.ps1` from the repository into
   the test folder (e.g. `D:\padboard-05-tests`).
5. Open a **normal** PowerShell there (not *as administrator*: the
   script stops if it is elevated) and run it as
   `powershell -ExecutionPolicy Bypass -File .\vdd-ccd-probe.ps1 -Action …`.

Each run appends to `vdd-ccd-probe.log` in that folder. Send it whole,
with your notes.

| Step | Do | Expected / to note |
|---|---|---|
| Sizes | Any run: its third line | `sizes: path 72 (72), mode 64 (64), target name 420 (420), source name 84 (84)`. Any other number: stop there and send the log (a wrong layout gives error 87 everywhere) |
| List | `-Action List` | Every target once. VDD's is marked `<== VDD`: note its `name` and `path` (Padboard will recognise it by them). Parsec's target, its name and path. The active monitors with their size and position |
| Detach | Move a window onto the VDD monitor, then `-Action Detach` | `validate 0`, `apply 0 (success) in N ms`. VDD is gone from the active paths and from *Settings → Display*. Note **where its window went** and how long until the desktop settles. Any other code (5 `ACCESS_DENIED`, 87, 1610): note it, then try the same from an elevated PowerShell with `-AllowElevated` and note whether that works |
| Attach right | `-Action Attach` | `apply 0`, the time. VDD active at **1728×1080**, right of the rightmost monitor, at y = 0. *Settings* shows it there; nothing else moved; no window jumped onto it |
| Attach left | `-Action Detach`, then `-Action Attach -Side Left` | Left of the leftmost monitor, 1728×1080. Then `-Action Detach` |
| Cycle | `-Action Cycle -Count 5` | Five detach / attach pairs, each `apply 0`. Note the times (min / max) and anything odd: flicker of the other monitors, the taskbar moving |
| Lock while attached | `-Action Attach` (no `-Save`), Win+L, unlock, `-Action List` | Still attached? |
| Reboot while attached, not saved | `-Action Attach` (no `-Save`), reboot, `-Action List` | **Detached** after the reboot, which Padboard would like, or attached? |
| Saved detach | `-Action Detach -Save`, reboot, `-Action List` | Still detached after the reboot (the state Padboard leaves at rest) |
| Win+P (the documented rescue) | `-Action Attach`, then Win+P → *Écran du PC uniquement*, then Win+P → *Étendre*, `-Action List` after each | After *PC uniquement*: VDD detached (and the other monitors too). After *Étendre*: is VDD back? Note which monitors come back. Then `-Action Detach -Save` |
| Monitor change while attached (optional) | `-Action Attach`, switch a physical monitor off and on (or unplug and plug its cable), `-Action List` | Does VDD stay attached, or does Windows restore a saved topology without it? |
| Parsec | Through all the steps above | Parsec's monitor unchanged in every `List` (same target, attached or not as before); Parsec still works |
| Bitdefender | Through all the steps | Any alert, ATC detection or quarantine (note it exactly) |
| Windows 10 | If a Windows 10 PC is at hand: the rows *Sizes* to *Cycle* | Same results |

**Afterwards**:
1. `-Action Detach -Save`.
2. Remove VDD as in section 21 (`pnputil /remove-device <its ROOT\DISPLAY\…>`,
   then `pnputil /delete-driver <oem#.inf> /uninstall`, as
   administrator).
3. Run `-Action List`: no target marked `<== VDD`.
4. Delete `C:\VirtualDisplayDriver`.

### 25.1 Results

Run on 2026-11-30 (13:55–15:04) on f67291e, Windows 11 Famille build
26300, RTX 4060, by Claude Code driving the probe from a **normal**
PowerShell (`elevated=False` on every run) and the tester doing Win+P
and the visual checks. Full log: `vdd-ccd-probe.log` (kept by the
tester).

**Answer: yes.** A standard, not elevated process detaches and attaches
VDD's monitor with `SetDisplayConfig`: every call returned `validate 0`
and `apply 0 (success)`, no administrator prompt.

- **Starting layout** (the tester's own, the reference to come back to):
  one active monitor, *LG ULTRAGEAR* (`GSM5BB1`), 1920×1080 at (0,0),
  main. Their second LG is deliberately inactive (remote access setup)
  and was left alone. Parsec's adapter (`ROOT\DISPLAY\0000`, 16
  `INDIRECT_WIRED` targets, none available) present, service running.
- **Sizes**: `path 72 (72), mode 64 (64), target name 420 (420),
  source name 84 (84)`.
- **Install** as in section 21, release 25.7.23, SHA-256
  `e24210692b44…e418b3a` checked, `MttVDD.dll` and `mttvdd.cat` valid
  (SignPath Foundation / GlobalSign GCC R45), 1728×1080 @ 60 added to
  `vdd_settings.xml` beforehand. `pnputil /add-driver` (`oem38.inf`),
  then the device through `hdwwiz` by the tester (`ROOT\DISPLAY\0001`;
  this build's `pnputil` cannot create a root device). Windows attached
  the new monitor by itself at (1920,0) in **800×600 @ 30 Hz**.
- **List**: VDD's target is named `VDD by MTT`, device path
  `\\?\DISPLAY#MTT1337#1&15ecd195&1&UID256#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}`,
  `outputTechnology` 5, its own adapter. **The adapter LUIDs change at
  every boot** (VDD 0:8650EA6 → 0:27661 → 0:27E8C, the LG's adapter
  too), and so do the GDI names (the LG went from `DISPLAY2` to
  `DISPLAY1`; VDD stayed `DISPLAY21`): Padboard must find VDD by name or
  device path only.
- **Detach**: 71–86 ms (`+save`: 88–101 ms). VDD gone from the active
  paths; *Settings → Display* shows display 2 greyed, "Connecté à
  Virtual Display Driver", "L'affichage 2 n'est pas actif". No black
  screen, no flicker, the taskbar did not move, settled at once. An
  Explorer window on VDD went to the LG's top left (≈ x 130, y 0) as a
  normal window, **not minimized** although *Réduire les fenêtres
  lorsqu'un moniteur est déconnecté* is on.
- **Attach right**: 61–79 ms (`+save`: 90 ms). 1728×1080 @ 60 Hz at
  (1920,0), top-aligned, the LG unchanged and still main, *Settings*
  shows it at the right, 100 %, *Étendre ces affichages*.
- **Attach left**: 78 ms, 1728×1080 at (-1728,0), the LG still main at
  (0,0).
- **Windows coming back**: with *Mémoriser les emplacements des fenêtres
  en fonction de la connexion du moniteur* on (the tester's setting),
  the Explorer window went **back onto VDD** at each single attach
  (right, then left: Windows remembers the monitor, not the place), but
  **stayed on the LG** through the Cycle (2 s between steps). Windows'
  restoration is not guaranteed either way.
- **Cycle** (`-Count 5`): every call `apply 0`; detach 81–86 ms, attach
  61–70 ms; no flicker, taskbar still, remote access fine throughout.
- **Lock while attached** (`LockWorkStation`): lock screen on the LG,
  unlocked normally, **still attached** afterwards.
- **Reboot while attached, not saved**: **detached** after the reboot,
  the LG alone and main (what Padboard wants).
- **Saved detach** (attach, then `Detach -Save`), reboot: still
  detached.
- **Win+P after an attach not saved**: the panel showed *Écran du PC
  uniquement* already selected while VDD was attached, and choosing it
  **did nothing**. *Étendre* then applied Windows' own saved topology:
  VDD attached in **800×600 @ 30 Hz** (the mode Windows chose at
  install), not 1728×1080. A second *Écran du PC uniquement* detached
  it. The documented rescue takes two steps in that case.
- **Win+P after an attach saved** (`Attach -Save`): the panel showed
  *Étendre*, and a single *Écran du PC uniquement* detached VDD at
  once. The rescue takes one step.
- **Monitor change while attached**: **not done** (it would have cut
  the tester's remote access, which streams the LG); later, on site or
  in rc.2.
- **Parsec**: its adapter and 16 targets unchanged in every `List`,
  never attached; service running throughout.
- **Bitdefender**: no detection and no quarantine during the session.
  Information notices only at the two reboots (applications allowed on
  the network, firewall status); the day's warnings came before the
  session (vulnerability scan around 10 h, microphone access through
  Settings around 12 h). Its `Quarantine\cache.db` was rewritten 25 s
  after the second boot, with nothing quarantined.
- **Windows 10**: not done (no Windows 10 PC).
- **Refresh rate**: the LG ended at 60 Hz where WMI read 179 at the
  start (the CCD path said 60.00 both times). The tester's remote
  access imposes 60 Hz when it reconnects, most likely after the
  reboots. The probe passes the LG's own path and modes back unchanged,
  but this was not proven here: open question in the design.

**Afterwards**: attach, `Detach -Save`, then (administrator, with the
tester's consent) `pnputil /remove-device "ROOT\DISPLAY\0001"` and
`pnputil /delete-driver oem38.inf /uninstall`, both successful;
`C:\VirtualDisplayDriver` deleted. `-Action List`: no target marked
`<== VDD`, no `mttvdd` in the driver store. The LG alone, 1920×1080 at
(0,0), main, as at the start; Parsec and the RTX 4060 OK. Left: the
non-present *Generic Monitor (VDD by MTT)* entry, as after section 21.

## 26. Release candidate 0.5.0-rc.2: the extended screen (#20, step 4)

The code of `feat/vdd` (`docs/design/second-screen.md`, section 7):
Virtual Display Driver installed by Padboard, attached only while the
tablet shows it. Start from a PC **without VDD** (section 25's
cleanup), Parsec left as is, on the installed Padboard (rc.2) or a CI
build. Keep `padboard.log`, and `%ProgramData%\Padboard\vdd\elevated.log`
after each install or removal.

| Step | Do | Expected / to note |
|---|---|---|
| Card | *Connexions*: the *Écran étendu* card | *Écran virtuel non installé*, *Installer l'écran virtuel…*; the library's *Second écran* says mirror |
| Dialog | Open it, read it | Separate project, MIT and MS-PL, what it installs, the control channel, Win+P, removal; both links open the project and its license |
| UAC refused | *Installer*, then *Non* at the prompt | *L'invite administrateur a été refusée : rien n'a été changé.*; nothing in Device Manager, no `C:\VirtualDisplayDriver` |
| Bitdefender ATC at install | Before *Installer*: note the Bitdefender notifications and quarantine; during and right after the install, watch them (an elevated process that downloads, then installs a driver) | Any ATC detection, alert or quarantine, exactly (name, process, time); `padboard-desktop.exe` still there and Padboard still running |
| Install | *Installer*, *Oui* | One prompt; the card says *installé*; `C:\VirtualDisplayDriver\vdd_settings.xml` has only 1728×1080 @ 60; *Settings → Display*: the virtual monitor present but **not active** (detached); no flicker of the main monitor; time from the click to done |
| Start right | Press *Second écran* on the tablet | `VDD's monitor attached` (side, `\\.\DISPLAYn`, rect) then `Windows capture started` with `Gdi(…)`; the tablet shows an **empty desktop** at 1728×1080 without bars; move a window onto it (right of the main monitor) and see it on the tablet |
| Touch | Tap, hold, drag, two-finger scroll on the tablet | The pointer lands **on the extended screen** where touched (not the main monitor) |
| Pointer | Move the mouse onto the extended screen | Seen once, real shape (section 24) |
| Stop | Volume key long press, then *Arrêter* on the PC | `VDD's monitor detached`; the window comes back to the main monitor; *Settings*: inactive again |
| Left | *À gauche*, start again | At the left of the main monitor, top-aligned; the main monitor stays main |
| Physical modes | On site, **no remote access**, the LG at 143 Hz or more: note its resolution and **refresh rate** (*Settings → Display → Advanced display*) before and after **each** attach (stream start), detach (stream stop), Win+P « Écran du PC uniquement » and Win+P « Étendre » | **Never changes** (same rate every time); otherwise the log has `a physical monitor changed` and the stream mirrors instead: note which step, the rates and the log lines |
| Lock | Win+L during a stream, unlock | The picture comes back (section 22's lock), still on the extended screen |
| Killed | During a stream, end `padboard-desktop.exe` in Task Manager | The virtual monitor stays attached; **Win+P → « Écran du PC uniquement »** detaches it in **one** step; restart Padboard: no recovery line (already detached) |
| Killed, relaunch | Kill again during a stream, then start Padboard without Win+P | `recovery: VDD's monitor was left attached …, detached` |
| Reboot attached | Kill during a stream, reboot without Win+P | After the reboot: attached or not (saved topology)? Padboard's launch (autostart on) detaches it |
| Quit | *Quitter Padboard* (tray) during a stream | Detached before exit |
| Parsec | `List` of section 25, or *Settings*, after a few streams | Parsec's monitors never attached nor changed |
| Remove | *Retirer l'écran virtuel*, *Oui* | Device gone (Device Manager, also hidden devices), no `mttvdd` in `pnputil /enum-drivers`, no `C:\VirtualDisplayDriver`; the card says not installed; *Second écran* mirrors |
| Remove refused | Install again, *Retirer*, *Non* | The message about Device Manager; still installed |
| Uninstaller | Install VDD again; *Settings → Apps → Padboard → Uninstall* | Confirmation page: *Retirer aussi l'écran virtuel*, **checked**; one prompt; VDD gone as above; refusing the prompt shows the message |
| Update | Install VDD, then install the next build over it | **No** VDD checkbox, VDD still installed and working |
| Bitdefender | Throughout | Any alert, ATC detection or quarantine (note it exactly) |
| Windows 10 | If available | Same |

### 26.1 Results (2026-11-30, Windows 11 26300)

**Answer: the extended screen works** (attach 81–106 ms, detach
96–113 ms, no admin, physical monitors untouched by Padboard), but the
**install** and **removal** paths have bugs to fix before rc.2 (list
at the end), and Windows' own attach at install changed a physical
monitor's refresh rate.

**Setup.** Times are local (UTC+1). `feat/vdd` 7cc1aad; artefact `padboard-windows-installer`
of run 46440261867 (built 23d9f5d, the same tree as b4012ed before
the branch was rewritten; docs only since), zip SHA-256 `0d969762…7429747`
= GitHub's digest, downloaded with `gh` (Chrome had blocked the zip as
« dangereux »: to check with the published installer, see
`releasing.md`). Installer SHA-256 `8DBD7CA9…249FAD5D` (VirusTotal
1/66: SecureAge only, as for 0.4.0), `padboard-desktop.exe` extracted
with 7-Zip into `C:\PadboardTest`, SHA-256 `B8D21936…482A61BA`
(VirusTotal 0/68). Test mode `%TEMP%\padboard-test-vdd`, port 47390,
`PADBOARD_SCREEN_SOURCE=screen`, a *Second écran* button added to the
test configuration; *Padboard (dev)* 0.5.0-dev on the tablet, adb of
the installed Padboard. The installed Padboard (older, no VDD code)
kept running, untouched. Tester **on site, no remote access**. Displays
read with section 25's probe (`-Action List` only, never Attach /
Detach). No simulated input on the PC: the tester clicked (UAC,
*Autoriser*, Win+P, Win+L, Settings); adb gestures on the tablet, on
the virtual screen only after a capture showing no window.

**Starting layout (the reference).** Two active monitors:
`\\.\DISPLAY1` LG ULTRAGEAR (`GSM5C8A`) 1920×1080 at (0,0), **main**,
**179.96 Hz** (dynamic refresh off); `\\.\DISPLAY2` LG ULTRAGEAR
(`GSM5BB1`) 1920×1080 at (1920,0), 143.98 Hz. Parsec's 16 targets
unavailable. No VDD (two leftover non-present `VDD by MTT` monitors of
section 25). Bitdefender: quarantine empty (`cache.db`,
`pending_actions.json` only), no alert since the afternoon.

| Step | Result |
|---|---|
| Card | OK: « Écran virtuel non installé : le second écran est un miroir de l'écran principal » + *Installer l'écran virtuel…*; library and inspector: « Miroir : la tablette montre un écran existant du PC, car ce PC ne sait pas encore en ajouter un » |
| Dialog | Texts OK (separate project, MIT and MS-PL, what is installed, control channel, Win+P, removal). **Both links open nothing in test mode**: `openHelp` goes through the action executor, which only records them (20 `open` in `actions.jsonl`). Same for every `openHelp` link |
| UAC refused | OK (*Non* at the prompt, 19:15:27): « L'invite administrateur a été refusée : rien n'a été changé. » in red; nothing installed by that attempt |
| Driver trust cancelled (by accident, the attempt before) | *Oui* at UAC, then **Annuler** at Windows' « Sécurité de Windows : voulez-vous installer ce logiciel de périphérique ? » (SignPath Foundation, not a trusted publisher on this PC): `UpdateDriverForPlugAndPlayDevicesW: 0xE0000243` (setupapi: « user does not trust signer »), elevated exit code 3, UI « Échec : UpdateDriverForPlugAndPlayDevicesW: 0xE0000243 ». **Left behind**: the device `ROOT\DISPLAY\0001` (`Root\MttVDD`, no driver, no class) and `C:\VirtualDisplayDriver\vdd_settings.xml` |
| Install (over the leftover) | *Oui*, then *Installer* in « Sécurité de Windows » (« Toujours faire confiance » unchecked), 24 s. **A second device was created** (`ROOT\DISPLAY\0002`): the leftover was not found (`elevated.rs` looks in the Display class only, the failed device had none). The driver went on both; Windows attached **both** monitors between the LGs (second LG moved to x 5376); Padboard's detach after install put it back (`a physical monitor changed with the detach`, 168 ms) |
| Removal (two devices) | Both devices removed, `oem38.inf` deleted, then **error**: « Échec : SetupUninstallOEMInfW oem38.inf: Le fichier spécifié est introuvable. (0x80070002) »: the same INF listed twice (once per device). `C:\VirtualDisplayDriver` and the marker left; a second *Retirer* (code 0) removed them |
| Install (clean) | One prompt + « Sécurité de Windows » *Installer*, ~6 s; one device `ROOT\DISPLAY\0001`, `oem38.inf` (MikeTheTech 11.30.4.434), `vdd_settings.xml` only 1728×1080 @ 60, monitor not active after it. **The LG main monitor went 179.96 → 143.98 Hz** and the tester saw **a black screen** at 19:25 (Windows' own attach at install; Padboard's detach compares only before / after itself, so it saw nothing). The tester set 179.96 Hz back by hand |
| Start right | 19:40:23: attach 81 ms (`allow_changes=false`), `\\.\DISPLAY41` at (3840,0) 1728×1080 (right of the second LG), duplication 0.23 s later, NVENC, GPU conversion, first picture 0.6 s after *Autoriser*. Tablet: empty desktop (wallpaper) full frame, no bars. LGs unchanged (179.96 / 143.98 Hz), no black screen nor flicker. A window dragged right of the second LG shows on the tablet and is usable |
| Frame rate | At rest 30.0 fps (never lower); while a window moves 40.8 → 94.4 → 72.5 → 33.3 over shortened windows (3–4 s instead of 10): above 60 is likely a counting artefact. Ack p50 17–23 ms |
| Touch | Tap: pointer and left click where touched on the virtual screen; hold: desktop context menu under the finger; drag: selection rectangle following the finger, released at the end; two-finger scroll (by the tester): OK. After the drag the pointer was not visible in the next capture |
| Pointer | One pointer, real shapes (arrow, hand on a link, text bar) |
| Stop | Volume long press alone stopped it (`stopped by the tablet reason=User`), detach 113 ms, *Arrêter* not needed; Settings: inactive again; no black screen; LGs unchanged |
| Left | 20:09:59: attach 102 ms, (−1728,0) top-aligned, LG still main at (0,0), rates unchanged, no flicker |
| Physical modes | Probe after every attach, detach, Win+P and lock: LG main 179.96 Hz and second LG 143.98 Hz **every time** (Padboard never changed them). The only change came from Windows at install (above) |
| Win+P (two LGs) | During a stream (« Étendre » highlighted): « Écran du PC uniquement » **turned the second LG off** and the tablet stayed **frozen on the last picture** with no explanation (log: `duplication lost` 0x887A0026, then `screen not back yet (lock screen, UAC?) … no output \\.\DISPLAY41 on the desktop`); « Étendre » brought back the second LG **and** the virtual screen at the same place (saved topology), capture back by itself after 13.9 s (16 attempts). Rates unchanged |
| Lock | Lock screen on the main LG only; tablet black like the second LG; back with the second LG at unlock. Log: lost, `input desktop: Accès refusé (0x80070005)`, back after 0.7 s (secure desktop), lost again at unlock, back after 2.5 s. **Distinct from Win+P's `no output … on the desktop`** |
| Killed | `Stop-Process` (= Task Manager's *End task*) of the test app during a stream (20:19:10): the virtual monitor stays attached; tablet: dimmed grid, « PC non connecté » |
| Killed, relaunch (main rescue) | Relaunched without anything else (20:27:11): `recovery: VDD's monitor was left attached (Padboard closed while it ran), detached` (WARN), detach 97 ms, 0.3 s after start |
| Killed, Settings (fallback rescue) | Killed again during a stream; *Settings → Display → the virtual screen → « Déconnecter cet écran »*: **one step, second LG stays on**; relaunch: `recovery: VDD's monitor was already detached` |
| Win+P rescue | Not used: it turns any other monitor off (row Win+P), see the fixes |
| Reboot attached | Killed during a stream (20:41:02), reboot without Win+P: **back attached** after the reboot (saved topology), at (−1728,0) as `\\.\DISPLAY21` (GDI name and LUIDs changed: Padboard finds it by name / path). The installed Padboard (no VDD code) started with Windows and left it. Test app relaunched by hand: `recovery: … left attached …, detached` (93 ms) |
| Quit | Test mode has no tray icon: closing its window during a stream quits through the same exit path: `duplication lost`, `detach … 96 ms`, `VDD's monitor detached`, then `exited` (20:36:48) |
| Parsec | Every probe of the session: its 16 targets unavailable, never active nor changed |
| Remove | *Retirer*, *Oui* (20:46:24, code 0): device removed, `oem38.inf` deleted, no `mttvdd` in `pnputil /enum-drivers`, no `C:\VirtualDisplayDriver`, no marker; LG rates unchanged (179.96 / 143.98 Hz); card « Écran virtuel non installé… », *Second écran* a mirror again. **No confirmation message**. Five non-present `VDD by MTT` monitors stay in Device Manager (two of section 25, three of today) |
| Remove refused | **Not done** (*Oui* clicked by mistake: the final removal); same elevation path as the refused install, already OK |
| Uninstaller, Update | **Skipped** (test mode, nothing installed): with the real rc.2 installed |
| Bitdefender | No alert, ATC detection nor quarantine from the start to the end (quarantine unchanged; `cache.db` rewritten at boot, normal) |
| Windows 10 | Not available |

**To fix in `feat/vdd` before rc.2** (tester's decisions):

1. **Physical modes around install and removal** (priority): read every
   physical monitor's mode (resolution, rate, position) **before**
   creating the device, and after the detach that follows the install
   put back any that changed, logged; same for the removal. A unit test
   of that comparison, and a test plan row (two monitors at different
   rates). The dialog warns that the screen may go black for a moment
   during the install.
2. **A failed install undoes itself**: an error after the device was
   created removes it and `C:\VirtualDisplayDriver`, unless a VDD was
   there before. Finding an existing device: look for `Root\MttVDD`
   whatever its class (a device whose driver failed has none).
3. **Windows' driver prompt**: the dialog announces « Sécurité de
   Windows » (publisher SignPath Foundation, click *Installer*, « Toujours
   faire confiance » can stay unchecked); cancelling it gets its own
   clear message (installation cancelled, nothing left), distinct from
   « invite administrateur refusée ».
4. **Removal**: dedupe the INF list; an INF already gone is not a
   failure; a confirmation « L'écran virtuel a été retiré. ». To
   evaluate: also remove the non-present monitors of VDD (only VDD's).
5. **Rescue text**: Win+P « Écran du PC uniquement » turns every other
   monitor off (and « Étendre » brings the saved virtual screen back).
   Main rescue: « relancez Padboard, il détache l'écran virtuel au
   démarrage »; fallback: *Paramètres → Écran → l'écran virtuel →
   Déconnecter cet écran*; Win+P only for a PC with one monitor. And
   « Si l'écran de la tablette reste allumé » → « Si l'écran virtuel
   reste actif sur le PC après la fermeture de Padboard (des fenêtres
   semblent disparaître) ».
6. **Virtual screen gone during a stream** (Win+P, Settings, Windows):
   after a few seconds without capture the tablet says so (e.g.
   « L'écran virtuel a été déconnecté sur le PC ») and resumes by itself
   if it comes back; told apart from the lock (`no output … on the
   desktop` vs `input desktop: Accès refusé`), where the current wait is
   right.
7. **Links of a dialog** never go through the action executor: they
   work in test mode as for real.
8. Refused prompt message: add « Le second écran reste disponible en
   miroir. ».

After the session: the layout is the reference again (LG main 179.96 Hz
at (0,0), second LG 143.98 Hz at (1920,0)), no VDD, `adb reverse
--remove tcp:47390`, `adb reverse tcp:47321 tcp:47321`, *Padboard (dev)*
stopped, `svc power stayon false`.

## 27. Release candidate 0.5.0-rc.2: the fixes of 26.1 (#20, step 4)

The fixes made after 26.1, on `feat/vdd` (or rc.2). As in 26: on site,
no remote access, two monitors at **different** rates (the LG main at
179.96 Hz, the second at 143.98 Hz), Parsec as is, a PC without VDD to
start. Before each install or removal, write down both monitors'
resolution, position and rate (section 25's `-Action List`, or
*Settings → Display → Advanced display*). Keep the test app's log and
`%ProgramData%\Padboard\vdd\elevated.log` (gone after a successful
removal: that is expected).

**Setup (2026-12-01): the real tablet app, the test app on the USB
port.** The tablet runs the **real 0.5.0-rc.1 in kiosk mode** (device
owner; *Padboard (dev)* uninstalled in 24.2). The test app takes the
place of the installed Padboard on port 47321:

1. Quit the installed Padboard (rc.1): tray → *Quitter Padboard*; no
   `padboard-desktop.exe` left from `D:\Programme Files\Padboard`
   (Task Manager, *Details*, column *Command line*). It holds port 47321
   and adb's tracking otherwise.
2. The `padboard-desktop.exe` of the CI artefact (installer extracted
   with 7-Zip into `C:\PadboardTest`, as in 26), started from
   PowerShell in system test mode:

   ```powershell
   $env:PADBOARD_TEST_DIR = "$env:TEMP\padboard-test-vdd"
   $env:PADBOARD_TEST_SYSTEM = "1"
   $env:PADBOARD_PORT = "47321"
   $env:PADBOARD_SCREEN_SOURCE = "screen"
   & C:\PadboardTest\padboard-desktop.exe
   ```

   Keep this window: every relaunch (*Killed, rescue*) uses the same
   variables. The log is `%TEMP%\padboard-test-vdd\app.log`.
3. Expected: the tablet connects over USB (the USB card: kiosk mode on,
   the peer check passed, nothing refused). The test app is 0.5.0-dev:
   it offers the tablet **no update** (the card says why), and the
   tablet shows the test configuration (its *Second écran* button from
   26). Its first *Second écran* asks on the PC (another device than the
   dev app): *Autoriser*.

System test mode really runs actions on the PC: on the tablet, press
only *Second écran* and navigation buttons, never a shortcut. In the
test app, never click *Libérer la tablette* nor *Activer le mode
kiosque*.

**What the rc.1 tablet cannot show** (to check again with rc.2 on both
sides):
- the stream's notice 05, « L'écran virtuel a été déconnecté sur le
  PC. … »: rc.1 does not know it, logs `unexpected stream message` and
  keeps the last picture, frozen, without a message;
- the dedicated refusal, « Le second écran a été refusé sur le PC. »
  (#70): rc.1 cannot read an error with that reason and shows **no
  banner at all** (not even the generic one); the tablet logs
  `ignoring unreadable message`.

The tablet's log: `& $adb logcat -d -s ScreenPlayer Session` (or the
whole `logcat -d` searched for those texts).

| Step | Do | Expected / to note |
|---|---|---|
| Links in test mode | The dialog's two links and the card's *Aide*, in the test app | The pages open in the browser; nothing new in `actions.jsonl` |
| Refusal | Only once: *Second écran*, then *Refuser* on the PC | Not offered, the grid stays; PC log `second screen refused on the PC`; **rc.1**: no banner (see above), the dedicated text is for rc.2 |
| Frame rate in mirror | Before installing VDD: a stream in mirror (both LGs at their rates), nothing moving for 10 s, then a 60 fps animation or a window dragged for 10 s; three times | `second screen stream fps=` never above **60** (24.3 on rc.1, one LG at 60 Hz: 78.4, 79.6 and 88.7 when motion started); pace lines `encoded=` ≤ 61 a second |
| Dialog | Read it | Announces « Sécurité de Windows » (SignPath Foundation, *Installer*, « Toujours faire confiance » unchecked) and a possible black screen; rescue = relaunch Padboard, else *Settings → Déconnecter cet écran*, Win+P only with one monitor |
| UAC refused | *Installer*, *Non* | « … rien n'a été changé. Le second écran reste disponible en miroir. » |
| Windows Security cancelled | *Installer*, *Oui*, then **Ne pas installer** in « Sécurité de Windows » | « L'installation du pilote a été annulée dans « Sécurité de Windows » : rien n'est resté sur le PC. … miroir. »; no `Root\MttVDD` device (Device Manager, hidden devices shown), no `C:\VirtualDisplayDriver`; `elevated.log`: `install failed: undoing it`, `install undone`; both monitors' modes as before |
| Install after a leftover | Only if a cancelled attempt still left a device (else skip): *Installer* | **One** `Root\MttVDD` device afterwards (`a Root\MttVDD device exists already: driver installed on it` in the log) |
| Install | *Installer*, *Oui*, *Installer* in « Sécurité de Windows » | `elevated.log`: `physical monitors before` (both, with their rates), then `physical monitors unchanged` **or** `a physical monitor changed: putting it back` followed by `physical monitors put back`; at the end both monitors at their rates and places (a black screen for a moment is allowed); note the times |
| Frame rate | A stream on the extended screen, drag a window around on it for 20 s | `second screen stream fps=` never above **60** (26.1: 72 and 94); pace lines `encoded=` ≤ 61 a second |
| Win+P during a stream | « Écran du PC uniquement » (the second LG goes off), wait 10 s, then « Étendre » | **rc.1**: the last picture stays, frozen, no message (tablet log `unexpected stream message`); **rc.2**: within ~3 s « L'écran virtuel a été déconnecté sur le PC. L'image revient dès qu'il est reconnecté. » over the last picture. PC log `no longer on the desktop … telling the tablet`; after « Étendre » the picture comes back by itself and the message goes (`back on the desktop`); a GDI name change, if any, is logged (`has another name now`) |
| Settings during a stream | *Settings → Display →* the virtual screen *→ Déconnecter cet écran*, then reconnect it (*Étendre ces écrans*) | Same as the row above |
| Lock during a stream | Win+L, wait 10 s, unlock | **No** message on the tablet (black then back as in 26.1) |
| Killed, rescue | Kill the test app during a stream; relaunch it from the same PowerShell window | The tablet shows its disconnected card, then reconnects; detached at launch (`recovery: … detached`); then kill again and use *Settings → Déconnecter cet écran*: one step, the second LG stays on |
| Remove | *Retirer l'écran virtuel*, *Oui* | « L'écran virtuel a été retiré. » in the card; no device, no driver package, no `C:\VirtualDisplayDriver`; Device Manager (hidden devices shown): **no** greyed-out « VDD by MTT » monitor left (other monitors' ghosts untouched); `%ProgramData%\Padboard\vdd` gone; both monitors' modes as before |
| Remove with two devices | Only if a leftover device can be reproduced (install cancelled in « Sécurité de Windows » on a build before these fixes, then installed): *Retirer* | No error; both devices removed, each INF deleted once (`already deleted` allowed) |
| Uninstaller, Update | As in 26, with rc.2 installed | **Not tonight**: with rc.2 |
| Bitdefender | Throughout | Any alert, ATC detection or quarantine |

**Afterwards.** No virtual screen left attached (only the two LGs, at
their rates and places). Close the test app's window (it quits: no tray
icon in test mode); no `padboard-desktop.exe` from `C:\PadboardTest`
left. Start the installed Padboard (Start menu); in its USB card the
tablet is connected, in kiosk mode, nothing refused. Then check the
redirection, with the installed Padboard's adb (or the one in `PATH`):

```powershell
& $adb reverse --list
```

Expected: a line `… tcp:47321 tcp:47321`. If it is missing:
`& $adb reverse tcp:47321 tcp:47321`. The tablet stays on the real
rc.1, in kiosk mode.

### 27.1 Results (2026-12-01 evening, Windows 11 26300, on site)

`feat/vdd` cc52271, CI artefact of run 46630422644 (zip SHA-256
`f61bffe692b8be8a92ac198585a6f2cddc4fd79628ca5cb2342253294c4d8fe4`
checked, installer `1AFE4280…`, `padboard-desktop.exe` 0.5.0-dev
`C7F912DB…` extracted with 7-Zip into `C:\PadboardTest`). Hugo on site:
DISPLAY1 LG 1920×1080 at (0,0) 179.96 Hz primary, DISPLAY2 LG at
(1920,0) 143.98 Hz, Parsec's targets inactive. Tablet: real
0.5.0-rc.1 (50001) in kiosk mode, device owner. Test app as in the
setup (`%TEMP%\padboard-test-vdd`, recreated empty: the *Second
écran* button put at row 3, column 4 of *Démo* by editing that test
`profiles.json`, the app closed). Hugo quit the installed rc.1 from
its tray icon first. Driving: the test app's buttons by UI Automation
(Invoke), the display settings and window drags with Windows-MCP
(allowed by Hugo for Padboard's windows, the display settings and
Win+P; its Registry, FileSystem, PowerShell, Process, Clipboard,
Scrape and MultiEdit tools denied), the tablet by adb outside the
picture; UAC and « Sécurité de Windows » answered by Hugo. Sound:
PRO X 100 %, MV6 100 % (Hugo's new reference), nothing muted. Times
local (the app log is UTC, one hour less).

At the start the PC still had **five non-present « Generic Monitor
(VDD by MTT) »** from earlier sessions (no device, no driver package,
no `C:\VirtualDisplayDriver`).

| Step | Result |
|---|---|
| Links in test mode | **OK.** Dialog: *Page du projet* and *Lire la licence* (20:41:36, 20:41:39) open the project and its `LICENSE` in Chrome; card *Aide* (shown once VDD is installed, 22:10:18) opens `docs/install-windows.md`; nothing in the log, no `actions.jsonl` |
| Refusal | **OK for rc.1.** 20:42:30 *Refuser*: `second screen refused on the PC`; the grid stays, **no banner**; tablet `ignoring unreadable message` (`ErrorReason` has no `screen_refused`). The refusal is not remembered: the next press asked again |
| Frame rate in mirror | **OK.** NVENC, GPU conversion, 1728×1080 @ 60. A page alternating 10 s still / 10 s moving (Chrome at 180 fps on the main LG), three times (21:18:46–21:19:46): the windows when motion starts **16.4 → 60.0, 26.3 → 47.6 → 60.0, 20.5 → 60.0**, never above 60 (24.3: 78.4, 79.6, 88.7); `encoded=` ≤ 61 a second; still: 0 acquired, 2 encoded a second. A first run whose « still » phases repainted (60 s of continuous 120 acquired a second): 60.0 / 60.1 at most, `encoded=` 60–61 |
| Dialog | **OK.** MIT with MS-PL parts, SignPath Foundation; what is installed (driver, device, `C:\VirtualDisplayDriver`, 1728×1080, no service or task); its open control channel; UAC then « Sécurité de Windows » (*Installer*, « Toujours faire confiance » can stay unchecked); a black screen for a moment; rescue = relaunch Padboard, else *Paramètres → Système → Écran → Déconnecter cet écran*. The dialog does not mention Win+P (the card's text after the install does: « Sur un PC à un seul écran, Win+P puis « Écran du PC uniquement » marche aussi (avec plusieurs écrans, cela éteint aussi les autres) ») |
| UAC refused | **OK.** 21:21:15 `administrator prompt refused`; « L'invite administrateur a été refusée : rien n'a été changé. Le second écran reste disponible en miroir. » |
| Windows Security cancelled | **OK.** 21:25:34–42, `elevated.log`: `physical monitors before` (both, with their rates), settings written, `Root\MttVDD device created`, `the driver was not accepted in « Sécurité de Windows »: 0xE0000243`, `install failed: undoing it`, `Root\MttVDD device removed`, **`VDD's non-present monitors removed removed=5`** (the old ghosts), `install undone`, settings folder deleted, `physical monitors unchanged`. Card: « L'installation du pilote a été annulée dans « Sécurité de Windows » : rien n'est resté sur le PC. Le second écran reste disponible en miroir. » No device, no driver package, no `C:\VirtualDisplayDriver`; both LGs as before |
| Install after a leftover | **Skipped**: nothing left |
| Install | **OK.** 21:28:47–57: `physical monitors before`, `VDD driver installed reboot=false`, **`physical monitors unchanged`**; card « Écran virtuel installé (Virtual Display Driver). Éteint au repos, allumé seulement quand la tablette l'affiche. »; the probe sees *VDD by MTT* detached, LGs at 179.96 / 143.98 Hz |
| Frame rate | **OK.** Attached at the right (`\\.\DISPLAY21`, 1728×1080 at (3840,0), 60 Hz, 90 ms, LGs unchanged). Padboard's window dragged on it for 22 s (21:29:51–21:30:13, Windows-MCP): `stream fps=` at most **59.1** (26.1: 72 and 94); `encoded=` at most 61 a second, once 62 over a 1010 ms window (61.4 a second); about 30 a second at rest |
| Win+P during a stream | **OK for rc.1.** Hugo: « Écran du PC uniquement », ~10 s, « Étendre ». 21:45:32 `duplication lost` (0x887A0026), 21:45:35.6 `the captured monitor is no longer on the desktop (Win+P, Settings?): telling the tablet`, `notice=DisplayGone` (3.5 s after the loss); 21:45:51.6 `back on the desktop`, `notice=None`; same GDI name. Tablet: the last picture frozen, no message (capture 21:45:41), `unexpected stream message` at 21:45:35 and 21:45:51; black for a moment at the new duplication, the picture back at 21:45:54. Both LGs back at their rates |
| Settings during a stream | **OK for rc.1**, same as Win+P: *Déconnecter cet affichage* + *Conserver* on screen 3 (21:47:15), `no longer on the desktop` 21:47:19.4, `DisplayGone`; *Étendre le Bureau à cet affichage* + *Conserver*: `back on the desktop` 21:47:44.5, `notice=None`; tablet `unexpected stream message` both times |
| Lock during a stream | **OK.** Locked by Hugo (22:07:40): lost, captured again on the lock screen after 702 ms; unlocked (22:07:54): back after 2507 ms. No `no longer on the desktop`, no notice, nothing in the tablet's log |
| Killed, rescue | **OK.** Killed during a stream (22:08:31): the tablet's « Connexion au PC perdue » card; VDD stayed attached (`DISPLAY21`). Relaunched (22:08:46): `recovery: VDD's monitor was left attached (Padboard closed while it ran), detached` (119 ms), tablet back at 22:08:47, only the LGs. New stream, killed again (22:09:12), *Paramètres → Écran → 3 → Déconnecter cet affichage → Conserver*: one step, the second LG stays on at 143.98 Hz. Next launch: `recovery: VDD's monitor was already detached` |
| Remove | **OK.** *Retirer l'écran virtuel* (no confirmation in Padboard, straight to UAC), *Oui*: `--remove-display-driver code=0` (22:11:13); « L'écran virtuel a été retiré. »; no *Virtual Display Driver* device, **no « VDD by MTT » monitor, not even non-present**, no driver package, no `C:\VirtualDisplayDriver`, no `%ProgramData%\Padboard\vdd`; Parsec's adapters untouched; LGs as before |
| Remove with two devices | **Skipped**: no leftover to reproduce |
| Uninstaller, Update | **Not tonight**: with rc.2 |
| Bitdefender | **Nothing shown** (Hugo), no quarantine (`Quarantine` unchanged since 17:33). Only trace: `C:\ProgramData\Bitdefender\Atc\Feedback` modified at 22:11:19, 6 s after the elevated removal, empty again (a file created and deleted); it had also changed at 10:52 during section 24 |

**Afterwards**: the test app closed from its window (22:14:50,
`exited`); the installed rc.1 started again (22:14:58), tablet over USB,
`adb reverse` `UsbFfs tcp:47321 tcp:47321`; only the two LGs at
179.96 / 143.98 Hz, no virtual screen, no VDD device. Logs in
`D:\padboard-s27` (`app-test.log`, `elevated-1-wsec-cancel.log`,
`elevated-2-install.log`, `vdd-ccd-probe-s27.log`, `padboard-real.log`).
Sound at the end (Hugo): PRO X 100 %, MV6 100 %, nothing muted, as at
the start.

## 28. Release candidate 0.5.0-rc.2 installed: update from rc.1, the extended screen in the real app (Bitdefender active)

The published rc.2 (pre-release `v0.5.0-rc.2`), not a CI artefact: a
draft is invisible to the update check and to the tablet update, so run
this section once it is published. Same PC as section 27, on site (the
monitors' rates matter), Bitdefender active with no exception for
Padboard, Parsec as is. Start from: the installed rc.1 with your
configuration, the SM-T580 on the real rc.1 (50001) in kiosk mode,
**no VDD** on the PC (section 27 removed it). Sections 25 to 27 ran the
extended screen in test mode: here it runs in the installed app, with
your configuration. Keep `padboard.log` (and `padboard.log.1`) and
`%ProgramData%\Padboard\vdd\elevated.log` after each install or removal
(gone after a successful removal: expected). About 1 h 30.

### 28.0 Before starting

- In rc.1: *Versions de test* **on**.
- Note the autostart state (`Run` value, `StartupApproved`, *Démarrage*
  card), the sound (playback and recording devices, volumes, mute) and
  both monitors (resolution, position, rate), to compare in 28.6.
- Note the Bitdefender state: quarantine list, and the time of the last
  change of `C:\ProgramData\Bitdefender\Atc\Feedback`.
- Quit Padboard and save both data folders, as in 13.0 (e.g. to
  `D:\padboard-backup-0.5.0-rc.1`).
- Start rc.1 again; the tablet connected over USB.

### 28.1 rc.1 → rc.2 from Padboard

| Check | Do | Expect |
|---|---|---|
| Update | *Rechercher*, *Télécharger*, *Quitter Padboard*, run the file | `padboard.log`: *update available version=0.5.0-rc.2*, *installer downloaded and checked*, not started by Padboard (the Explorer shows the file); SHA-256 `ce5f243cc35f644ebebc99b81a584b648263974ea122b1a18ed8967e5969f206`; no folder page, no VDD checkbox (an update); configuration and `Run` value kept; one entry in *Settings → Apps* (0.5.0-rc.2) |
| First launch | Start it, watch 5 min | *second screen encoders [H264]*; *Connexions*: the *Écran étendu* card says « Écran virtuel non installé : le second écran est un miroir de l’écran principal. »; the tablet connects over USB; no `recovery:` line about VDD |
| Tray by hand | As in 24.6 | As in `docs/releasing.md`'s checklist; start Padboard again afterwards |

### 28.2 SM-T580: rc.1 → rc.2 over USB

| Check | Do | Expect |
|---|---|---|
| Update | *Mettre à jour vers 0.5.0-rc.2* in the USB card | *updating a USB tablet*, then *tablet updated over USB* from 50001 to 50002; the app comes back in front by itself; reconnected over USB |
| Kiosk mode kept | `& $adb shell dpm list-owners`, `& $adb shell dumpsys activity activities \| Select-String mLockTaskModeState` | Still device owner, `LOCKED`, Padboard's home entry in front; the USB row says *Mode kiosque actif* with the **bottom-left** corner |

### 28.3 The extended screen, installed by the real app

| Check | Do | Expect |
|---|---|---|
| Dialog | *Installer l’écran virtuel…* | As in 27.1 (*Dialog*): separate project, MIT and MS-PL, SignPath Foundation, what is installed, the control channel, the black screen, the rescue; both links open in the browser |
| Install | *Installer*, *Oui* at the prompt, *Installer* in « Sécurité de Windows » | One administrator prompt; `VDD driver installed`, `physical monitors unchanged`; the card says « Écran virtuel installé (Virtual Display Driver). Éteint au repos, allumé seulement quand la tablette l’affiche. »; both monitors at their rates; no virtual monitor active in *Settings → Display* |
| Start | Press *Second écran* on the tablet | No question (the tablet is still in *Second écran autorisé* from rc.1); `VDD's monitor attached` at the side chosen in the card; an empty desktop at 1728×1080 on the tablet; a window moved onto it shows there; touches land on it; `stream fps=` never above 60 |
| Stop | Hold a volume key; again, then *Arrêter* on the PC | `VDD's monitor detached` each time; the monitors as before |
| Bitdefender | During the install and the first stream | Nothing shown, no quarantine, `padboard-desktop.exe` still there; note any change of `Atc\Feedback` (time) |

### 28.4 The tablet's messages (rc.2 on both sides)

| Check | Do | Expect |
|---|---|---|
| Virtual screen disconnected (Win+P) | During a stream: Win+P « Écran du PC uniquement », wait ~10 s, then « Étendre » | Within a few seconds the tablet shows « L’écran virtuel a été déconnecté sur le PC. L’image revient dès qu’il est reconnecté. » over the last picture (`notice=DisplayGone`); after « Étendre » the message goes and the picture comes back (`notice=None`); no `unexpected stream message` on the tablet (`& $adb logcat -d -s ScreenPlayer Session`); both monitors back at their rates |
| Virtual screen disconnected (Settings) | During a stream: *Settings → Display*, the virtual screen, « Déconnecter cet écran » (*Conserver*), then « Étendre le Bureau à cet affichage » | Same message, then the picture back |
| Refusal | *Connexions* → *Second écran autorisé*: *Retirer* the tablet; press *Second écran*, *Refuser* on the PC | The grid stays with the banner « Le second écran a été refusé sur le PC. » (not the generic « L'action a échoué sur le PC. »); PC log `second screen refused on the PC` |
| Refusal after 60 s | Press *Second écran* again, answer nothing for 60 s | The question closes by itself; the same banner on the tablet |
| Allowed again | Press again, *Autoriser* | The extended screen starts; the tablet is back in *Second écran autorisé* |

### 28.5 Uninstaller, then rc.2 installed again

| Check | Do | Expect |
|---|---|---|
| Installer over itself | VDD installed: run the rc.2 installer again (the file of 28.1) | **No** *Retirer aussi l’écran virtuel* checkbox (an update); after it, Padboard starts with VDD still installed (card), and a stream still uses the extended screen |
| Uninstaller | *Settings → Apps → Padboard → Uninstall* | Confirmation page: « Retirer aussi l’écran virtuel (Virtual Display Driver) », **checked**; leave *delete the app data* **unchecked**; one administrator prompt, *Oui*; the tablet shows its disconnected card meanwhile |
| VDD gone | After the uninstall | No *Virtual Display Driver* in Device Manager (hidden devices shown too), no « VDD by MTT » monitor, no `mttvdd` in `pnputil /enum-drivers`, no `C:\VirtualDisplayDriver`, no `%ProgramData%\Padboard\vdd`; Parsec's adapters untouched; both monitors at their rates |
| Data kept | Before reinstalling | Both data folders still there (compare with 28.0's backup) |
| rc.2 again | Download the rc.2 installer from the release page with the browser, run it | Installed as a new install (folder page shown); Padboard starts with **your configuration**: profiles, paired devices, *Second écran autorisé*, preferences; autostart as noted in 28.0 (a `Run` value removed by the uninstaller is written again at launch and logged); the card says not installed, *Second écran* mirrors; the tablet reconnects over USB, still in kiosk mode |
| VDD again (optional) | Install VDD again if you want the extended screen day to day | As in 28.3 |
| Bitdefender | Whole section 28 | No detection, no quarantine; any ATC feedback change noted with its time |

### 28.6 Afterwards

Restore the autostart state and the sound noted in 28.0 if they
changed, compare the configuration with the backup of 28.0 (expected
differences: `update-pending.json`, `screen-devices.json`), leave rc.2
installed, the tablet on rc.2 in kiosk mode, `& $adb reverse --list`
showing `tcp:47321 tcp:47321`, and Bitdefender on. Send the report (a
table per subsection, the exact texts shown where they differ,
Bitdefender's events) with `padboard.log`, `padboard.log.1` and the
`elevated.log` files kept.

### 28.7 Results (2026-12-02, Windows 11 26300, remote)

Run remotely (Moonlight / Sunshine) with Windows-MCP for the clicks and
adb for the tablet; Hugo answered the administrator prompts, « Sécurité
de Windows » and ran the installers. **One monitor only**: both LG
monitors were switched off at the wall, Windows saw only the LG
ULTRAGEAR (`\\.\DISPLAY2`, RTX 4060) at 1920×1080, **143,98 Hz** (its
maximum), the reference of the whole session, checked with
`vdd-ccd-probe.ps1 -Action List` after every step: 143,98 Hz every
time. The two-monitor case is **covered by 27**. Bitdefender: no alert,
no quarantine, `Atc\Feedback` (01/12 22:11:19) and the quarantine folder
unchanged from 28.0 to the end. Logs, probes and captures kept in
`D:\padboard-rc2`.

**Result: OK except two problems** — the uninstaller never offers to
remove VDD (28.5, bug), and the capture follows the wrong monitor after
a duplicate → extend switch (28.4, bug).

#### 28.0

| Item | State |
|---|---|
| *Versions de test* | On |
| Autostart | `Run` = `"D:\Programme Files\Padboard\padboard-desktop.exe" --hidden`, `StartupApproved` `02` (enabled), *Démarrage* on |
| Monitor | LG ULTRAGEAR 1920×1080 at (0,0), 143,98 Hz (only one, see above) |
| Tablet | rc.1 (50001), device owner, `LOCKED`, `adb reverse` `tcp:47321` |
| Backup | `%APPDATA%\io.github.hugoambiehl.padboard` copied (Padboard quit) to `D:\padboard-backup-rc1`, 12 files, hashes kept |

#### 28.1 rc.1 → rc.2 from Padboard — OK

| Check | Result |
|---|---|
| Update | Automatic check found rc.2 at launch + 10 s (`update available version=0.5.0-rc.2`), *Rechercher* too; *Télécharger*: `installer downloaded and checked`, not started (the Explorer opened on the file); SHA-256 `ce5f243c…f206` OK; *Quitter Padboard*, installer run by hand: no folder page, no VDD checkbox; one entry (0.5.0-rc.2); `Run` and configuration kept. `update-pending.json` absent afterwards |
| First launch | `update installed version=0.5.0-rc.2`, `start with the session: entry refreshed`, encoders [H264] `mirror=true`, tablet over USB; card « Écran virtuel non installé : le second écran est un miroir de l’écran principal. »; no WARN / ERROR / `recovery:` in 5 min |
| Tray by hand | Closing hides at once, *Ouvrir Padboard* shows it, *Quitter Padboard* exits (`quit from the tray`); started again, tablet back in 10 s |

#### 28.2 SM-T580 rc.1 → rc.2 over USB — OK

`updating a USB tablet`, APK checked, `tablet updated over USB from=50001
to=50002` in 3 s, reconnected 1 s later; still device owner, `LOCKED`,
`.HomeAlias` in front; USB row « Version 0.5.0-rc.2 installée », kiosk
corner **bottom-left**.

#### 28.3 The extended screen — OK

| Check | Result |
|---|---|
| Dialog | Texts as in 27.1; both links opened in the browser |
| Install | One prompt + « Sécurité de Windows » (Hugo); `elevated.log`: 1728x1080 @ 60, `Root\MttVDD device created`, `VDD driver installed reboot=false`, `physical monitors unchanged`, exit 0 (2 min 14 s); a freeze under 1 s on the PC during the driver install; « VDD by MTT » present, not active; LG 143,98 Hz; card « Écran virtuel installé (Virtual Display Driver). Éteint au repos, allumé seulement quand la tablette l’affiche. » |
| Start | No question; `VDD's monitor attached side=Right gdi=\\.\DISPLAY21` at 1920,0 1728×1080, NVENC; the tablet shows the desktop (wallpaper, dock); the Padboard window moved onto it shows there. `stream fps` 28–46, never above 60. Touches **not tested** (Hugo's rule: no gesture on the picture; covered by 27 / 24.8) |
| Stop | Volume long press: `stopped by the tablet reason=User`, `VDD's monitor detached`; *Arrêter* on the PC: `stopped on the PC`, detached; LG alone at 143,98 Hz both times |
| Bitdefender | Nothing |

#### 28.4 The tablet's messages — OK, one bug

| Check | Result |
|---|---|
| Win+P, try 1 (11:01 UTC) | « Écran du PC uniquement »: `notice=DisplayGone` 4,3 s later, message shown over the picture. Then **I pressed Win+P again while the Projeter panel was still open** (it stays open after a choice): that moves the selection one step, so Windows switched to **Dupliquer** (LG at 1728×1080, cloned with VDD; Sunshine's log shows only its own capture restarting). Padboard followed the GDI name: *VDD's monitor has another name now from=\\.\DISPLAY21 to=\\.\DISPLAY2*, sent `notice=None` and streamed the clone. After « Étendre » (LG back to 1920×1080, VDD at `\\.\DISPLAY21`) **the capture stayed on `\\.\DISPLAY2`, now the LG: the tablet showed the main monitor**. Stopped by volume; LG 143,98 Hz |
| Win+P, try 2 (12:00 UTC) | « Écran du PC uniquement », 20 s watched: LG alone at 143,98 Hz, no switch to duplicate; `DisplayGone` 3,5 s after; « Étendre » clicked in the open panel: capture back on `\\.\DISPLAY21` (1920,0), `notice=None`, the right desktop. No `unexpected stream message` |
| Settings | With one physical monitor the menu has no « Déconnecter cet écran » (Dupliquer / Étendre / Afficher uniquement sur 1 / 2): « Afficher uniquement sur 1 », *Conserver*: `DisplayGone`; « Étendre ces affichages », *Conserver*: `None`, picture back, capture on `\\.\DISPLAY21` |
| Refusal | *Retirer*: `device no longer allowed`, the card disappears (empty); *Refuser*: banner « Le second écran a été refusé sur le PC. » for 3–4 s, PC log `second screen refused on the PC` (tablet: `ActionFailed: second screen refused on the PC`) |
| Refusal after 60 s | The question closed itself at 60,0 s; same banner |
| Allowed again | *Autoriser*: extended screen started; the tablet back in the list (« Autorisé le 2 déc., 13:05 ») |

Bug (rc.2, Windows `screen/windows/`): the capture finds VDD's monitor
by its GDI name. After a duplicate → extend switch the name
`\\.\DISPLAY2` belongs to the LG, and Padboard streams a physical
monitor in extended mode. Expected: look VDD's monitor up again by its
path (`MTT1337`) at every topology change, never capture a physical
monitor in extended mode, and treat VDD in duplicate as disconnected
(`DisplayGone`) instead of streaming the clone.

Text: the card's help says « Déconnecter cet écran », absent on a PC
with one physical monitor (« Afficher uniquement sur 1 » there).

#### 28.5 Uninstaller, then rc.2 again — one bug

| Check | Result |
|---|---|
| Installer over itself | « Ajouter/Réinstaller un composant » → *Suivant* → finished, no other page: no VDD checkbox. Padboard restarted, `mirror=false`; device `ROOT\DISPLAY\0001` OK, `mttvdd.inf` (oem142), marker kept (11:54:45); a stream started without question on `\\.\DISPLAY21`; configuration identical (hashes) |
| Uninstaller | **Problem**: the confirmation page shows only « Supprimer les données de l'application » (left unchecked), **never** « Retirer aussi l’écran virtuel », although `%ProgramData%\Padboard\vdd\installed-by-padboard.json` exists (readable by `BUILTIN\Utilisateurs`). Cause in `installer.nsi` `un.ConfirmShow`: `SendMessage $HWNDPARENT ${WM_GETFONT} 0 0 $1` overwrites `$1` (the inner dialog) with the font, so the second `CreateWindowEx` gets the font as parent, fails silently, and the removal never runs. Uninstalled anyway (Hugo's choice): no prompt; tablet on its screensaver « PC non connecté » |
| VDD gone | Not by the uninstaller (bug above): device, driver, `C:\VirtualDisplayDriver` and the marker stayed, VDD's monitor inactive, LG 143,98 Hz. Removed afterwards by *Retirer l’écran virtuel* in the reinstalled rc.2 (one prompt, `--remove-display-driver code=0`): no device (hidden ones included), no `mttvdd` in `pnputil /enum-drivers`, no `C:\VirtualDisplayDriver`, no `%ProgramData%\Padboard\vdd`; Parsec's adapter untouched; card « L’écran virtuel a été retiré. » then « Écran virtuel non installé … » |
| Data kept | Identical to 28.0's backup: `identity`, `obs`, `paired-devices`, `preferences`, `profiles`, `tls-key`; differ as expected: `screen-devices.json` (re-allowed in 28.4), `updates/` (rc.2 APK instead of rc.1), logs. `Run` value removed by the uninstaller, `StartupApproved` kept |
| rc.2 again | The same file (hash checked) in `D:\Programme Files\Padboard`, folder page shown; Padboard started with the configuration (profile Hugrill and its pages, *Second écran autorisé* SM-T580); WARN `start with the session: the entry was missing (…), written again`, `Run` back, `StartupApproved` `02`; tablet reconnected over USB in 1 s, kiosk kept |
| Bitdefender | Nothing during the whole section |

#### 28.6 Afterwards

rc.2 installed, VDD removed (by the card, see 28.5), SM-T580 on rc.2
(50002), device owner, `LOCKED`; `adb reverse --list`: `UsbFfs
tcp:47321 tcp:47321`; LG at 143,98 Hz; autostart as in 28.0;
configuration as in 28.5.

## 29. Release candidate 0.5.0-rc.3 installed: the fixes of 28.7

The published rc.3 (pre-release `v0.5.0-rc.3`), as in 28. Three fixes
of 28.7: the uninstaller's *Retirer aussi l'écran virtuel* checkbox (it
never appeared: `$1` overwritten by the font in `un.ConfirmShow`), the
capture finding VDD's monitor by its device path (`MTT1337`) at every
attempt and every second, never by a GDI name kept from before (after
« Dupliquer » then « Étendre » it streamed the LG), a copy counting as
disconnected, and the card's rescue text fitted to the number of
physical monitors. Start from 28.6: rc.2 installed, **no VDD**, the
SM-T580 on rc.2 (50002) in kiosk mode. One monitor is enough (as in
28.7); with the other two switched on, run *Rescue text* twice.
Bitdefender active. Keep `padboard.log` and `elevated.log` as in 28.
About 45 min.

### 29.1 Update, then VDD

| Check | Do | Expect |
|---|---|---|
| PC rc.2 → rc.3 | As in 28.1 | *installer downloaded and checked*, not started; SHA-256 `fe8fb1d3cc300ac0a8cbe95832cda3c58c890f742db6f4f8aaa2fff0fe983db8`; no VDD checkbox; configuration and `Run` kept; one entry (0.5.0-rc.3) |
| SM-T580 rc.2 → rc.3 | As in 28.2 | *tablet updated over USB* from 50002 to 50003; still device owner, `LOCKED` |
| VDD | *Installer l'écran virtuel…*, as in 28.3 | `VDD driver installed`, `physical monitors unchanged`; monitors at their rates |
| Rescue text | Read the card under *Position* | **One monitor**: « … Sinon : Win+P puis « Écran du PC uniquement », ou Paramètres → Système → Écran, menu des écrans, « Afficher uniquement sur 1 » … », no « Déconnecter cet écran ». **Two monitors or more** (reopen *Connexions*): « … choisis l'écran virtuel, puis « Déconnecter cet écran ». Évite Win+P « Écran du PC uniquement » … » |

### 29.2 Copy, then extend

Press Win+P **once** per step and close the *Projeter* panel (Échap)
before the next one: it stays open after a choice, and a second Win+P
moves its selection (28.7).

| Check | Do | Expect |
|---|---|---|
| Copy | During a stream: Win+P « Dupliquer » | Within ~4 s the tablet shows « L'écran virtuel a été déconnecté sur le PC. … » over the last picture, **never** the LG's picture; log *the captured output is no longer VDD's own screen, looking it up again* (or *duplication lost*), then *no longer on the desktop or is a copy* with `VDD's monitor is a copy of another monitor`, `notice=DisplayGone` |
| Back to extend | Win+P « Étendre » | Message gone, VDD's empty desktop back on the tablet (not the LG's: move a window onto it to be sure), `notice=None`; *duplication started* with `output=\\.\DISPLAY…` being VDD's (the LG's own number differs) |
| Copy from « PC only » | Win+P « Écran du PC uniquement », wait ~10 s, « Dupliquer », wait ~10 s, « Étendre » (28.7 try 1, on purpose) | Message from the first step to the last, never a picture of the LG; then VDD's desktop back |
| Settings | *Settings → Display*: « Dupliquer ces affichages », *Conserver*; then « Étendre ces affichages », *Conserver* | Same as *Copy* and *Back to extend* |
| Monitors | After each step | LG at its rate (143,98 Hz in 28.7) |

### 29.3 Uninstaller with the checkbox

| Check | Do | Expect |
|---|---|---|
| Uninstaller | VDD installed by Padboard: *Settings → Apps → Padboard → Uninstall* | Confirmation page: « Supprimer les données de l'application » **and** « Retirer aussi l'écran virtuel (Virtual Display Driver) », **checked**, under it; leave the data box unchecked; one administrator prompt, *Oui* |
| VDD gone | After it | As in 28.5 (*VDD gone*, expected column): no device (hidden ones too), no `mttvdd` driver, no `C:\VirtualDisplayDriver`, no `%ProgramData%\Padboard\vdd`; Parsec untouched; monitors at their rates |
| rc.3 again | Run the rc.3 installer (same file) | Your configuration, autostart written again at launch; card « Écran virtuel non installé … »; tablet back over USB in kiosk mode |
| Bitdefender | Whole section | Nothing |

### 29.4 Afterwards

As in 28.6, with rc.3: VDD installed again only if you want it day to
day. Send a table per subsection.

### 29.5 Results (2026-12-02, Windows 11 26300, remote)

Run remotely (Moonlight / Sunshine) as in 28.7: Windows-MCP for the
clicks, adb (Padboard's copy) for the tablet; Hugo answered the
administrator prompt, « Sécurité de Windows » and ran the installer and
uninstaller. **One monitor**: LG ULTRAGEAR (`\\.\DISPLAY2`, RTX 4060)
1920×1080 at **143,98 Hz**, checked with `vdd-ccd-probe.ps1 -Action
List` at the start, after each VDD step and at the end (9 probes):
143,98 Hz every time. Bitdefender: no alert, no quarantine,
`Atc\Feedback` (01/12 22:11:19) and the quarantine folder unchanged
from start to end. Logs, probes and tablet captures in
`D:\padboard-rc3`; configuration saved beforehand (Padboard quit) to
`D:\padboard-backup-rc2`, 13 files, hashes kept.

**Result: OK.** The three fixes of 28.7 work. One reserve (29.2,
*Settings*: one blurred frame of the LG's content on the tablet during
Windows' mode-change transition) and one text detail (install dialog).
*Rescue text* with two monitors or more: **to do on site**.

#### 29.1 Update, then VDD — OK

| Check | Result |
|---|---|
| PC rc.2 → rc.3 | *Rechercher*: `update available version=0.5.0-rc.3`; *Télécharger*: `installer downloaded and checked`, not started (`no trusted publisher in this build`), the Explorer on the file; SHA-256 `fe8fb1d3…3db8` OK. *Quitter Padboard*, installer run by Hugo: no folder page, no VDD checkbox. `update installed version=0.5.0-rc.3`, `start with the session: entry refreshed`; one entry 0.5.0-rc.3 in `D:\Programme Files\Padboard`; `Run` kept; configuration identical to the backup (only logs differ, `update-pending.json` gone) |
| SM-T580 rc.2 → rc.3 | *Mettre à jour vers 0.5.0-rc.3*: `tablet updated over USB from=50002 to=50003` in 6 s, reconnected 1 s later; device owner, `LOCKED`, `.HomeAlias` in front; USB row « Version 0.5.0-rc.3 installée » |
| VDD | One prompt + « Sécurité de Windows » (Hugo); `elevated.log`: `physical monitors before … LG ULTRAGEAR 1920x1080 at (0,0) 143.98 Hz`, `Root\MttVDD device created`, `VDD driver installed reboot=false`, `physical monitors unchanged`, code 0 (26 s); « VDD by MTT » present, not active; LG 143,98 Hz |
| Rescue text, one monitor | Card: « … Sinon : Win+P puis « Écran du PC uniquement », ou Paramètres → Système → Écran, menu des écrans, « Afficher uniquement sur 1 » (le numéro de ton écran, pas celui de l'écran virtuel), puis « Conserver les modifications ». » — no « Déconnecter cet écran ». **Text detail**: the install dialog (*Installer l'écran virtuel…*) still says « Sinon : Paramètres → Système → Écran, l'écran virtuel, « Déconnecter cet écran ». » whatever the number of monitors |
| Rescue text, two monitors or more | **To do on site** |

#### 29.2 Copy, then extend — OK, one reserve

Stream started with no question (`VDD's monitor attached side=Right
gdi=\\.\DISPLAY38`, 1920,0 1728×1080; `duplication started …
output=\\.\DISPLAY38`); the LG stays `\\.\DISPLAY2`. One Win+P per
step, panel closed with Échap each time (Win+P opened on the current
mode, no cycling). Tablet captured every ~2 s during each step (bursts
in `D:\padboard-rc3`, contact sheets `sheet-*.png`).

| Check | Result |
|---|---|
| Copy (Win+P « Dupliquer ») | `duplication lost` (0x887A0026), `VDD's monitor is a copy of another monitor`, WARN *no longer on the desktop or is a copy … telling the tablet*, `notice=DisplayGone` 4,4 s after the switch; the message over the last picture of VDD; **never** the LG's picture (14 captures) |
| Back to extend (Win+P « Étendre ») | `duplication started … output=\\.\DISPLAY38`, *the captured monitor is back on the desktop*, `notice=None`; VDD's desktop on the tablet (wallpaper, dock); the Padboard window moved onto it (Win+Maj+→) showed on the tablet, then moved back |
| Copy from « PC only » | « Écran du PC uniquement » → `VDD's monitor is not on the desktop`, `DisplayGone` 3,8 s after; 10 s; « Dupliquer » → still `DisplayGone` (`is a copy`, retried 33 times in 30 s); 10 s; « Étendre » → `output=\\.\DISPLAY38`, `None`. Message from the first step to the last, never the LG (32 captures) |
| Settings | « Dupliquer ces affichages », *Conserver*: `is a copy`, `DisplayGone` 3,7 s after; « Étendre ces affichages », *Conserver*: `output=\\.\DISPLAY38`, `None`, VDD's desktop back. **Reserve**: one capture (15:24:20, 0,4 s after `None`) shows a **blurred** picture of the LG's content (the Settings window with the « Conserver » box) on the tablet, then VDD's desktop from the next one (2 s later). The capture was on VDD's output, so it is most likely Windows' own mode-change transition drawn on the new monitor, not Padboard capturing the LG; not seen with Win+P (bursts every ~2 s, so a short frame may be missed). To look at again on site |
| Monitors | LG 1920×1080 143,98 Hz after each step; in copy the LG at 1728×1080 143,98 Hz cloned with VDD (60 Hz) |
| Stop | Volume long press: `stopped by the tablet reason=User`, `VDD's monitor detached`; LG alone at 143,98 Hz. `stream fps` never above 60 (max 59,1) |

#### 29.3 Uninstaller with the checkbox — OK

| Check | Result |
|---|---|
| Uninstaller | Confirmation page (Hugo): « Supprimer les données de l'application » (left unchecked) **and** « Retirer aussi l'écran virtuel (Virtual Display Driver) », checked; one prompt, *Oui* |
| VDD gone | No *Virtual Display Driver* device (hidden ones included), no « VDD by MTT » monitor (no ghost), no `mttvdd` in `pnputil /enum-drivers`, no `C:\VirtualDisplayDriver`, no `%ProgramData%\Padboard` (so its `elevated.log` is gone, as expected); Parsec Virtual Display Adapter `ROOT\DISPLAY\0000` OK; LG 143,98 Hz |
| Data kept | Identical to the backup: `identity`, `obs`, `paired-devices`, `preferences`, `profiles`, `screen-devices`, `tls-key`; differ as expected: logs, `updates/` (rc.3 APK). `Run` removed by the uninstaller, `StartupApproved` kept (`02`) |
| rc.3 again | The same file, in `D:\Programme Files\Padboard`; WARN `start with the session: the entry was missing (…), written again`, `Run` back; configuration identical (hashes); `mirror=true`, card « Écran virtuel non installé : le second écran est un miroir de l'écran principal. »; tablet over USB 2 s after launch, kiosk kept |
| Bitdefender | Nothing during the whole section |

#### 29.4 Afterwards

rc.3 installed in `D:\Programme Files\Padboard`, VDD removed, SM-T580 on
rc.3 (50003), device owner, `LOCKED`, `.HomeAlias` in front; `adb
reverse --list`: `UsbFfs tcp:47321 tcp:47321`; LG at 143,98 Hz;
autostart as before (`Run` + `StartupApproved` `02`). Sound to be
checked by Hugo.

## 30. Before 0.5.0, on site: two monitors, back to extend

rc.3 installed (29.4), on site, **both LGs on**, VDD installed again
(*Installer l'écran virtuel…*: its dialog still gives the old rescue
text, fixed for 0.5.0), the SM-T580 on rc.3 over USB. About 15 min.

| Check | Do | Expect |
|---|---|---|
| Rescue text, two monitors | *Connexions*, card under *Position* | « … choisis l'écran virtuel, puis « Déconnecter cet écran ». Évite Win+P « Écran du PC uniquement » : il éteindrait aussi tes autres écrans. » |
| Back to extend, watching the tablet | During a stream: *Settings → Display* « Dupliquer ces affichages », *Conserver*; then « Étendre ces affichages », *Conserver*, **eyes on the tablet** (or film it with a phone); three times | At the switch back, at most a short blurred picture **while the PC's monitors themselves change mode** (Windows' transition), then VDD's desktop; never a sharp, steady picture of an LG. Log after `notice=None`: one *duplication started* with VDD's `output`, **no** *the captured output is no longer VDD's own screen* (a capture of an LG would be dropped within 1 s with that line) |
| Monitors | At the end | Both LGs at their rates |

Send one table; then VDD stays or goes as you want day to day.

### 30.1 Results (2026-12-02 evening, Windows 11 26300, on site)

Hugo at the PC, **both LGs on**: `\\.\DISPLAY1` LG ULTRAGEAR 1920×1080
at (0,0) **179,96 Hz** (primary), `\\.\DISPLAY2` LG ULTRAGEAR at
(1920,0) **143,98 Hz**, checked with `vdd-ccd-probe.ps1 -Action List`
at the start, after the install, during the stream, after each switch
back and at the end (7 probes): same rates every time. rc.3 installed
(29.4), SM-T580 on rc.3 (50003) in kiosk mode over USB. Windows-MCP for
the clicks (Padboard, *Settings → Display*), Padboard's adb for the
tablet; Hugo answered the administrator prompt and « Sécurité de
Windows ». Bitdefender: nothing during the session (`Atc\Feedback`
still 01/12 22:11:19; quarantine `cache.db` rewritten at the 17:11 boot,
as usual). Logs, probes, PC and tablet captures in `D:\padboard-s30`.

**Result: OK.**

| Check | Result |
|---|---|
| VDD install (needed first: the rescue text is only shown with VDD) | *Installer l'écran virtuel…* (the dialog still has the old « Déconnecter cet écran » text, as expected for rc.3); `physical monitors before … 179.96 Hz … 143.98 Hz`, `VDD driver installed reboot=false`, `physical monitors unchanged`, code 0 (16 s from the click) |
| Rescue text, two monitors | Card under *Position*: « Si l'écran virtuel reste actif sur le PC après la fermeture de Padboard (des fenêtres semblent disparaître) : relance Padboard, il le détache au démarrage. Sinon : Paramètres → Système → Écran, choisis l'écran virtuel, puis « Déconnecter cet écran ». Évite Win+P « Écran du PC uniquement » : il éteindrait aussi tes autres écrans. » (`pc-02-card-rescue-two-monitors.png`). **OK** |
| Stream | *Second écran* on the tablet, no question: `VDD's monitor attached side=Right gdi=\\.\DISPLAY21` (3840,0) 1728×1080 @ 60, `duplication started … output=\\.\DISPLAY21`; VDD's desktop on the tablet |
| Back to extend, three times | Settings, screen 3 (VDD) « Dupliquer le Bureau sur 2 et 3 » (the secondary LG, so the primary never changed mode), *Conserver*; then « 2\|3 » « Étendre le Bureau sur 2 et 3 », *Conserver*. Each copy: `duplication lost` (0x887A0026), *is a copy*, `notice=DisplayGone` 3,5–4,3 s after. Each return: **one** *duplication started* with `output=\\.\DISPLAY21` (VDD's), *the captured monitor is back on the desktop*, `notice=None` 0,5–0,9 s later (21:22:25, 21:23:02, 21:23:34 UTC); **no** *no longer VDD's own screen* line in the whole log. Tablet captured every ~3,5 s (`sheet-r1-r2.png`, `sheet-r3.png`): during the copy the message over VDD's last picture; at each return one **black** frame with the message, then VDD's desktop; never a picture of an LG nor of the Settings window. Not watched by Hugo at the right moment; the tablet captures (one every ~3,5 s) show no picture of an LG at any return |
| Stop | Volume long press: `stopped by the tablet reason=User`, `VDD's monitor detached`; `stream fps` max 46,1 |
| VDD removed | *Retirer l'écran virtuel*, one prompt (Hugo): `--remove-display-driver` code 0. No *Virtual Display Driver* device (hidden ones included), no « VDD by MTT » monitor (no ghost), no `mttvdd` in `pnputil /enum-drivers`, no `C:\VirtualDisplayDriver`, no `%ProgramData%\Padboard`; Parsec Virtual Display Adapter `ROOT\DISPLAY\0000` OK |
| Monitors | At the end: `\\.\DISPLAY1` 179,96 Hz (primary), `\\.\DISPLAY2` 143,98 Hz, nothing else active |
| Tablet at the end | 50003, `LOCKED`, `.HomeAlias` in front; `adb reverse --list`: `UsbFfs tcp:47321 tcp:47321` |

The 29.2 reserve (one blurred LG frame after Settings « Étendre ») was
not seen again on the captures (a frame shorter than ~3,5 s may still
be missed): on site, with two monitors and the copy made with the
secondary LG, the return gives a black frame only.

## 0.5.0 final

### Results (2026-12-03 morning, Windows 11 26300, remote)

Hugo remote (Moonlight/Sunshine, set not to touch the monitors), **one
LG**: `\\.\DISPLAY1` LG ULTRAGEAR 1920×1080 **143,98 Hz** (primary,
`vdd-ccd-probe.ps1 -Action List` at the start and at the end). Published
0.5.0 (latest) over rc.3; SM-T580 on rc.3 (50003) in kiosk mode over USB.
Windows-MCP in Padboard only, Padboard's adb for the tablet. Backup of
`%APPDATA%\io.github.hugoambiehl.padboard` (12 files, not read) in
`D:\padboard-backup-rc3`, SHA-256 manifest in `D:\padboard-final`, with
the logs and captures.

**Result: OK.**

| Check | Result |
|---|---|
| Start | rc.3 running since the 09:03 boot (`--hidden`); `Run` = `"D:\Programme Files\Padboard\padboard-desktop.exe" --hidden`, `StartupApproved` `02`; tablet 50003, `LOCKED`, device owner; `adb reverse --list`: `UsbFfs tcp:47321 tcp:47321`. Bitdefender: quarantine `cache.db` rewritten at the 09:03 boot (as usual), nothing else |
| Offered | Header badge « Mise à jour 0.5.0 » already there (check at launch); *Rechercher*: « La version 0.5.0 est disponible. » |
| Download | *Télécharger*: `installer downloaded and checked version="0.5.0"`, `the installer is not started by Padboard why="no trusted publisher in this build"`; the Explorer opened on `D:\Téléchargements\Padboard_0.5.0_x64-setup.exe` selected, 5 773 038 bytes, SHA-256 `7d3f842a807ec8ab30d4af5e599db838f45830731255990d49b6422336f20d8b` (the published one). Bitdefender: nothing |
| Install | Hugo quit from the tray and ran the installer: Padboard 0.5.0 in *Apps*, exe 0.5.0, started at the end (`update installed version=0.5.0`, `start with the session: entry refreshed`). No directory page, no Bitdefender notification (Hugo) |
| Configuration | Every file of the backup has the same SHA-256 after the update, except the logs (rotated, as expected) |
| Startup | `Run` value unchanged, `StartupApproved` `02`; **no WARN or ERROR** in the 0.5.0 log; tablet back over USB at once; `no update prereleases=true` |
| Tablet update | USB card, *Mettre à jour vers 0.5.0*: `tablet APK downloaded and checked`, `tablet updated over USB from=50003 to=50099` 3 s after the click, reconnected 1 s later; « Version 0.5.0 installée. » Tablet: 0.5.0 (50099), `LOCKED`, device owner, `.HomeAlias` in front |
| Second screen (mirror, no VDD) | *Second écran* (page 2), no question (remembered): `duplication started … output=\\.\DISPLAY1`, `encoder ready encoder="NVIDIA H.264 Encoder MFT" … 1728x1080 @ 60`; the PC's desktop on the tablet with black bars. `stream fps` 37,3–41,0 while the desktop moved (3,9–20,9 when still): only as many pictures as the desktop changes; `skipped_no_credit=0`, `skipped_encoder_busy=0`, 24–29 acquire timeouts a second, encoder latency ~20 ms. Nothing on screen played a video (not ~60 for that reason; accepted by Hugo) |
| Stop | `adb shell input keyevent --longpress KEYCODE_VOLUME_DOWN`: `stopped by the tablet reason=User`, `Windows capture stopped`; the tablet back to its grid |
| End | LG at 143,98 Hz; `adb reverse --list`: `UsbFfs tcp:47321 tcp:47321`; tablet 50099, `LOCKED`, device owner. Bitdefender: quarantine unchanged, `Atc\Feedback` unchanged (01/12); one new 1 859-byte file in `Desktop\ctc\ior` at 09:20:57 (the install, same size as the daily ones, three old ones pruned). Sound (Hugo): PRO X 100 %, Shure MV6 found at 88 % instead of 100 % (likely MOTIV Mix's automatic gain, not Padboard; put back to 100 %), nothing muted |

## 31. Release candidate 0.6.0-rc.2 installed: long press, double tap and held keys (#36)

A button may now hold its hotkey while the finger is down (*Maintenir les
touches tant que le doigt est posé*), or have a second action on a long
press (500 ms) and on a double tap (second tap within 300 ms; the single
tap then waits up to 300 ms). All of it is decided on the PC: the
tablet app is unchanged (0.5.0 works). Held keys go up when the finger
lifts, when the session ends, and when the tablet has said nothing for
~6 s (it pings every 5 s), without waiting for the session to close
(20 s).

**One pass for sections 31 to 35**, on the installed 0.6.0-rc.2 and the
tablet's real app on rc.2, over USB then Wi-Fi (no test mode, no branch
build). It starts with the update of the PC and the tablet from rc.1 to
rc.2 (31.0). The rows without a mark were done on rc.1 from a remote
session (*31–35 remote results*, below); those that rc.2 does not change
are marked **[déjà vérifié en rc.1]** and are not done again. rc.2
changes only the HTTP error text (32 *Error*), the *Programme en cours…*
list (34 *Link a program*), the Project Aeternum pack (35 *Aeternum*) and
the editor's page scroll (31.0 *Editor scroll*). Order: 31.0, then over
USB 31.1, 31.2, 32, 33, 34, 35 and the USB rows of 31.4; then over
Wi-Fi 31.3 (with the Wi-Fi rows of 31.4 and of 32 to 34); 31.5 last.
About 1 h 15.

Marks in the tables (a whole subsection when in its title):

- **[on site]**: you at the PC, the tablet in hand, a real program
  receiving the keys or showing the result (Notepad, Calculator…).
- **[ETS2]**: Euro Truck Simulator 2 running too, in a truck. Group
  them: 31.2, 31.4 *ETS2*, 34 *Game*, 35 *Trucks pack in the game*.
- **[déjà vérifié en rc.1]**: passed on rc.1 this afternoon, unchanged
  in rc.2: skip it.

Rows without a mark only need the editor, the files and `padboard.log`
(`$log`, section 1): they can be done from a remote session.

Everything is made in a profile **« Test 0.6 »** shown on the tablet,
never in your own profiles (made on rc.1 this afternoon with the buttons
below, and « Calc », « ETS2 / ATS »: kept by the update, used as they
are); real keystrokes go to the window in front,
so keep Notepad (or the game) in front while pressing.

### 31.0 Setup

| Check | Do | Expect |
|---|---|---|
| Install | The rc.2 installer from the draft (SHA-256 checked against `SHA256SUMS`), over rc.1, Bitdefender active (*Real update with an antivirus*, from rc.1) | No directory page, no Bitdefender alert; configuration kept (« Test 0.6 », « Calc », « ETS2 / ATS », the approved commands); *À propos*: 0.6.0-rc.2 |
| Tablet | USB card: *Mettre à jour vers 0.6.0-rc.2* | rc.2 (`versionCode 60002`), kiosk mode kept, reconnects over USB |
| Wi-Fi | Pair the tablet over Wi-Fi (*Associer un appareil*; never done on this PC, see the rc.1 results) | Listed as paired over Wi-Fi (needed for 31.3) |
| Test profile | « Test 0.6 », *Afficher sur la tablette* | The tablet shows it with its buttons (Page 1, Discord, Site) |
| Editor scroll | « Feux » selected (its long press is a hotkey); scroll the inspector to its end with the wheel and on; then the same with *Combo* | Only the inspector scrolls: never the whole page (no blank strip at the bottom, no page scrollbar; rc.1 did) |

Preparation in « Test 0.6 » (page 1), **ETS2's default keys**
(check yours in *Options → Commandes*) **[déjà vérifié en rc.1]**: the
buttons are there.

| Button | Action | Behaviour |
|---|---|---|
| Klaxon | Raccourci clavier `H` | *Maintenir les touches…* ticked |
| Frein moteur | Raccourci clavier `B` | *Maintenir les touches…* ticked (ETS2: engine brake set to *hold*, not *toggle*) |
| Appel de phares | Raccourci clavier `J` | *Maintenir les touches…* ticked |
| Feux | Raccourci clavier `L` | *Ajouter un appui long*: Raccourci clavier `K` (high beams) |
| Warnings | Raccourci clavier `F` | *Ajouter un double appui*: Raccourci clavier `Espace` (parking brake) |
| Combo | Raccourci clavier `C` (cruise control) | Long press `K`, double tap `F` |

Check in the editor first **[déjà vérifié en rc.1]**: a held button
cannot get a long press or a double tap (both *Ajouter* greyed out, the
reason under them); a button with one cannot be held (box greyed out,
« Impossible avec un appui long ou un double appui… »); the replica
shows a hand (held), a timer (long press) and « 2× » (double tap) after
the label; the second action's *Type d'action* never offers *Second
écran*. **[on site]**, still to do: *Tester l'action* of each second
action runs it on the PC (Notepad open, nothing else focused).

A key injected by Padboard is **not repeated** by Windows while held
(the auto-repeat comes from the keyboard driver): Notepad shows one
letter whatever the hold. The hold itself is seen in a game (ETS2) or
with the key's state, read every 5 ms in PowerShell (`0x48` = H, `0x42`
= B; Ctrl+C to stop):

```powershell
Add-Type -Name K -Namespace W -MemberDefinition '[DllImport("user32.dll")] public static extern short GetAsyncKeyState(int k);'
$keys = 0x48, 0x42; $was = @{}
while ($true) { foreach ($k in $keys) { $d = [W.K]::GetAsyncKeyState($k) -lt 0
  if ($d -ne [bool]$was[$k]) { '{0:HH:mm:ss.fff} {1:X2} {2}' -f (Get-Date), $k, $(if ($d) {'down'} else {'up'}); $was[$k] = $d } }
  Start-Sleep -Milliseconds 5 }
```

Copy `padboard.log` before quitting Padboard (it starts afresh at each
launch); the activity card (*Connexions*)
names each press: nothing, « appui long », « double appui » or
« maintenu ».

### 31.1 Notepad first (USB) **[on site]**

An untitled Notepad in front, the key-state script above running
beside it, the tablet over USB.

| Check | Do | Expect |
|---|---|---|
| Held key | Hold *Klaxon* 2 s | One `h` in Notepad (an injected key is not repeated); the script shows H down at the touch (+0,12 s) and up at the lift, ~2 s later; activity « maintenu » |
| Short tap on a held button | Tap *Klaxon* | One `h` (the key stays down at least 20 ms) |
| Two held at once | Hold *Klaxon*, then *Frein moteur* with another finger, lift *Klaxon*, then *Frein moteur* | One `h` then one `b` in Notepad; the script: H down, B down, H up at the first lift, B up at the second (both down in between) |
| Long press | Hold *Feux* ~1 s | One `k` at ~0,6 s after the touch (0,12 s for the tablet, then 0,5 s), none at the lift; activity « appui long » |
| Tap with a long press | Tap *Feux* | One `l`, at the lift |
| Double tap | Tap *Warnings* twice quickly | One ` ` (space), no `f`; activity « double appui » |
| Single tap with a double tap | Tap *Warnings* once | One `f`, ~0,3 s after the tap (the wait for a second tap) |
| Both | *Combo*: tap, double tap, hold 1 s | `c` (after ~0,3 s), `f`, `k` |
| Slow double tap | *Warnings*: two taps ~0,6 s apart | Two `f`, no space |

### 31.2 Euro Truck Simulator 2 (USB) **[on site] [ETS2]**

ETS2 in a truck, engine running, parked. ETS2 reads the keyboard at
each frame: this is the check that matters.

| Check | Do | Expect |
|---|---|---|
| Horn | Hold *Klaxon* 3 s | Horn sounds the whole time, stops at the lift (not before, not 6 s later) |
| Short horn | Tap *Klaxon* | A short blast (not nothing) |
| Engine brake | Drive at ~50 km/h, hold *Frein moteur* 3 s | Engine brake icon on the dashboard while held, off at the lift |
| Flash | Hold *Appel de phares* 1 s | High beams flash while held |
| Long press | Tap *Feux*, then hold it 1 s | Tap: light mode changes; hold: high beams on (light mode unchanged) |
| Double tap | Tap *Warnings*, then double tap it | Tap: hazard lights after ~0,3 s; double tap: parking brake, hazards unchanged |
| Page swipe | Start a swipe on *Klaxon* towards the next page | Nothing sounds (a swipe sends no press), or a blast ending when the pager takes over |

### 31.3 Over Wi-Fi **[on site]**

After 32 to 35 over USB. Unplug the USB cable: the tablet goes over to
Wi-Fi by itself (header: Wi-Fi, its latency; note it).

| Check | Do | Expect |
|---|---|---|
| Notepad | 31.1 again: *Held key*, *Long press*, *Double tap*, *Single tap with a double tap* | As over USB; a double tap still recognised (the 300 ms are counted on the PC, between the two messages: Wi-Fi jitter can split a quick double tap, note it) |
| ETS2 **[ETS2]** | 31.2: *Horn*, *Long press*, *Double tap* | As over USB |

### 31.4 Contact lost during a hold **[on site]**

| Check | Do | Expect |
|---|---|---|
| Cable (USB) | Notepad: hold *Klaxon*, pull the USB cable while holding, keep the finger down | The script shows H up within 6 s (probably at once: adb closes the connection); `padboard.log`: *held keys released: the session ended* (or *: the tablet is silent*). Plug back: the tablet reconnects, nothing pressed |
| Wi-Fi off | Over Wi-Fi (31.3): hold *Klaxon*, turn the tablet's Wi-Fi off from its quick settings with another finger | H up **5 to 7 s** after the last ping, not 20 s; `padboard.log`: *held keys released: the tablet is silent* `silent_ms≈6000`, then 20 s later the session closed (*lost*) |
| Wi-Fi back | Turn Wi-Fi on, lift the finger | Reconnects; nothing pressed, no key stuck (type in Notepad with the PC's keyboard: normal letters, no Shift / Ctrl stuck) |
| ETS2 **[ETS2]** | *Wi-Fi off* again with *Klaxon* held in the truck | The horn stops within ~7 s |
| Quit | Hold *Klaxon* (USB) and click *Quitter Padboard* in the tray menu with the mouse | H up; `padboard.log` (copy it before starting Padboard again): *held keys released on exit*. Start Padboard again |
| Edit | Hold *Klaxon* and, on the PC, change its key to `G` in the editor | H up at once (the button changed) |

### 31.5 Afterwards

Show your usual profile on the tablet again, then delete « Test 0.6 »
and the profiles and pages imported or made in 34 and 35 (your own
profiles' linked applications unchanged). What stays, harmless: the
approved commands and programs in `command-approvals.json` (fingerprints
only); a secret no button uses any more is dropped from `secrets.json`
at the next launch. The tablet back in kiosk mode on your profile, over
USB. Send a table per subsection, with `padboard.log`; any key that
stayed down, with the log lines around it.

## 32. 0.6.0-rc.2 installed: HTTP requests and commands (#37)

A button may send an HTTP request (a secret header kept apart, in
`secrets.json`) or run a program with its arguments, without a shell,
only once approved on the PC. Same pass as 31, in « Test 0.6 »;
*Tester l'action* in the inspector is enough, no tablet needed except
where said.

| Check | Do | Expect |
|---|---|---|
| Library **[déjà vérifié en rc.1]** | *Bibliothèque*: « Requête HTTP » and « Commande » | Both listed, with their icons |
| GET **[déjà vérifié en rc.1]** | A button « Requête HTTP », method GET, address `https://example.org/`, *Tester l'action* | « Action exécutée »; `padboard.log`: *HTTP action sent* `status=200 OK`, `url=https://example.org/` |
| Error | Address `https://example.org/nothing-here?token=abc`, *Tester* | « La requête a répondu 404 Not Found » on the button and in the activity card (rc.2; rc.1 said « Échec de l'action »), never the address; `abc` nowhere in `padboard.log` |
| Unreachable **[déjà vérifié en rc.1]** | Address `http://127.0.0.1:9/`, *Tester* | « Fonction système indisponible » within ~1 s (`cannot reach`) |
| Secret **[déjà vérifié en rc.1]** | Add a header `Authorization`, click the key, type `Bearer test-secret-123`, Tab | Field shows « •••••• (enregistrée) »; `profiles.json` (`%APPDATA%\io.github.hugoambiehl.padboard\`) has a `secretId`, not the value; `secrets.json` has it; `test-secret` nowhere in `padboard.log` |
| Command, not approved **[déjà vérifié en rc.1]** | A button « Commande », program `notepad.exe`, one argument `C:\Windows\win.ini` | Orange card « Une commande de ce bouton n'est pas encore approuvée… »; *Tester*: « Commande pas encore approuvée sur le PC »; Notepad does not open |
| Approve **[déjà vérifié en rc.1]** | *Approuver la commande*, then *Tester* | The card goes; Notepad opens `win.ini` (close it without typing in it: never a test area). *Tester* waits up to 30 s (« Action exécutée » at once if you close Notepad before), then « Action exécutée » with Notepad **left open**; `padboard.log`: *command still running: left running*, then *command finished* when you close it |
| Time limit **[déjà vérifié en rc.1]** | Same button, *Attente maximale (s)* `2`, *Tester* | « Action exécutée » after 2 s, Notepad still open |
| Changed **[déjà vérifié en rc.1]** | Change the argument to `C:\Windows\system.ini` | The card is back: not approved any more |
| No console **[déjà vérifié en rc.1]** | Program `cmd.exe`, arguments `/c`, `echo hello & exit 3`; approve, *Tester* | **No console window flashes**; « Échec de l'action » (`exited with code 3`); `padboard.log`: *command finished* with `code=3`, `stdout="hello"` |
| No shell **[déjà vérifié en rc.1]** | Program `cmd.exe`, arguments `/c`, `echo`, `%USERPROFILE%` (three fields) | `stdout` shows `%USERPROFILE%` expanded by cmd itself, the argument reached it whole (Padboard adds no shell of its own) |
| Folder **[déjà vérifié en rc.1]** | Program `cmd.exe`, arguments `/c`, `cd`; *Dossier de travail* empty, then `C:\Windows` | `stdout`: your user folder, then `C:\Windows` |
| From the tablet **[on site]** | Press the approved Notepad button on the tablet over USB, and again over Wi-Fi in 31.3 | Notepad opens; the tablet keeps answering (other buttons work) while it is open |

Afterwards: deleted with « Test 0.6 » in 31.5.

## 33. 0.6.0-rc.2 installed: pick an installed application (#47)

« Application… » lists the Start menu's applications (desktop programs
and Microsoft Store apps, from `shell:AppsFolder`) with their icons; the
button gets the application's name and starts it through
`shell:AppsFolder\<id>`. Option: bring it to the front when it is
already running. Same pass as 31 and 32, in « Test 0.6 »; *Tester
l'action* is enough, except where said. Optional, from a terminal in
the repo: `cargo run -p padboard-actions --example apps` prints every
entry (name, target, icon size) and how long the list took.

| Check | Do | Expect |
|---|---|---|
| List **[déjà vérifié en rc.1]** | Drag *Lancer une application* onto an empty cell; **Application…** | A dialog with the Start menu's applications in alphabetical order, each with its own icon (sharp, transparent background, not a black square); no uninstallers, help files or web links; it opens within ~2 s (`--example apps` gave the time) |
| Search **[déjà vérifié en rc.1]** | Type `calc`, then `edit` | Calculatrice only; then the text editors (accents ignored: `editeur` finds « Éditeur ») |
| Store app **[déjà vérifié en rc.1]** | Pick **Calculatrice**, *Tester l'action* | The button is named « Calculatrice », icon *Calculator*; the field shows `shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App`; Calculator opens |
| Desktop program **[déjà vérifié en rc.1]** | Same with a program installed for all users (e.g. Notepad++, 7-Zip, VLC, OBS) | Named after it, starts; the field shows `shell:AppsFolder\{…}\…\x.exe` or an id |
| Browse **[déjà vérifié en rc.1]** | **Application…** → *Parcourir…* | The old file dialog (Start menu's `Programs`, `.exe` / `.lnk`) |
| Front, Store app **[on site]** | Calculatrice button: tick « Si elle est déjà ouverte, l'afficher au premier plan »; Calculator open behind another window, then minimized; press **from the tablet** each time | Calculator comes to the front (restored when minimized), no second Calculator; `padboard.log`: *brought the running application forward* `done=true` |
| Front, program **[on site]** | Same with Notepad++ (or the program of the previous row), from the tablet | Its window comes forward, no second instance |
| Front, closed **[on site]** | Close it, press again | It starts (nothing found, opened as usual) |
| Front, a `.exe` **[on site]** | A button made with *Parcourir…* on an `.exe`, the option ticked, program open, from the tablet | Its window comes forward |
| Over Wi-Fi **[on site]** | In 31.3: the Calculatrice button from the tablet, Calculator behind another window | Comes to the front, as over USB |
| Front, no focus steal **[on site]** | While Padboard's own window has the focus, press from the tablet | The application comes forward; if Windows refuses, its taskbar button flashes (`done=false`): note which |

Afterwards: deleted with « Test 0.6 » in 31.5.

## 34. 0.6.0-rc.2 installed: profiles that follow the application in front (#39)

A profile may list applications; when one comes to the front, the
tablet shows that profile, keeps it when another window comes forward,
and goes back to the profile shown before when the application
**closes**. A manual « Afficher sur la tablette » wins until the
application in front changes. Same pass as 31 to 33, over USB (one row
over Wi-Fi in 31.3); `padboard.log` logs every switch
(*auto profile: …*).

| Check | Do | Expect |
|---|---|---|
| Link **[déjà vérifié en rc.1]** | Create a profile « Calc »; profile menu → *Applications liées…* → *Application installée…* → Calculatrice | Listed as « Calculatrice » with its id (`Microsoft.WindowsCalculator_…!App`) or `calculatorapp.exe` |
| Link a program | « Calc »: remove `notepad.exe` and `mspaint.exe` (linked on rc.1), then *Programme en cours…* (Notepad open): search `note` → `notepad.exe`; then type `mspaint.exe`, *Ajouter* | The list holds only programs with a taskbar window (rc.2; rc.1 listed every process), by name, without those already linked nor `applicationframehost.exe`; three applications listed; `profiles.json`: `apps` with `program` (and `aumid` for Calculatrice) |
| Store app in front **[on site]** | Open Calculator | Within ~1 s the tablet shows « Calc »; the editor's header: « Sur la tablette : Calc (Calculatrice) »; the profile menu's tablet mark on « Calc » |
| Alt-tab **[on site]** | Click the desktop, Explorer, a browser | The tablet stays on « Calc » |
| Close **[on site]** | Close Calculator | Within ~2 s the tablet is back on the profile shown before; the header chip goes; `profiles.json` `activeProfileId` unchanged throughout; `padboard.log`: *auto profile: the application closed* `program=calculatorapp.exe`. **rc.2 fails here** (never back: it followed `applicationframehost.exe`, the frame every Store app shares, Settings included); fixed after rc.2, to check again on the next candidate |
| Program in front **[on site]** | Notepad in front, then closed | Same: « Calc », then back |
| Manual **[on site]** | Notepad in front (« Calc » shown); in the editor open the other profile, *Afficher sur la tablette* | The tablet shows it and keeps it while Notepad stays in front; click another window then Notepad again: « Calc » again |
| Two apps **[on site]** | Link Paint to another profile; Notepad in front (« Calc »), then Paint | The tablet follows Paint's profile; closing Notepad changes nothing; closing Paint goes back to the profile shown before Notepad |
| Elevated **[on site]** | Run Notepad as administrator, bring it to the front | Note whether it switches (Padboard reads the program of an elevated window with limited rights: expected to work) |
| Game **[on site] [ETS2]** | Done with 35's trucks pack (its profile is linked to `eurotrucks2.exe`): start ETS2 from Steam, full screen | « ETS2 / ATS » shows; back when the game quits |
| Over Wi-Fi **[on site]** | In 31.3: Calculator opened, then closed | The tablet follows over Wi-Fi too |
| CPU **[déjà vérifié en rc.1]** | Task Manager while nothing is linked, then with links | Padboard's CPU unchanged at rest (the list is read every 0.5 s only while a profile has applications) |

Afterwards: « Calc » and the other test profiles deleted in 31.5.

## 35. 0.6.0-rc.2 installed: packs (#38)

A pack is a profile or a page as a file. The editor offers the packs
shipped with Padboard (ETS2 / ATS, Discord, OBS, Project Aeternum) and
imports any other from a file; profiles and pages are exported from the
profile menu and the page menu. Same pass as 31 to 34, over USB. rc.2
gives the Project Aeternum pack its real shortcuts (row *Aeternum*: 35
buttons on four pages, F13–F24 alone, with Ctrl, with Shift).

| Check | Do | Expect |
|---|---|---|
| List **[déjà vérifié en rc.1]** | Profile menu → *Importer un pack…* | The four built-in packs, in French, each with its description |
| Profile pack **[déjà vérifié en rc.1]** | Pick ETS2 / ATS | Summary: 1 page, 15 buttons, the setup text, *Afficher ce profil quand…* ticked with `eurotrucks2.exe, amtrucks.exe…`; *Importer comme nouveau profil* opens « ETS2 / ATS » in the editor |
| Its keys **[on site]** | *Afficher sur la tablette*; Notepad in front; press *Carte*, hold *Klaxon* 1 s | *Carte* types the character of the key at M's place on a QWERTY keyboard: `,` in AZERTY, `m` in QWERTY (the pack stores physical keys, `KeyM`; ETS2 reads positions too); *Klaxon*: one `h`, held as in 31.1 *Held key* |
| Trucks pack in the game **[on site] [ETS2]** | ETS2 in a truck (34 *Game*: the profile comes by itself); press *Clignotant gauche*, *Feux*, *Warnings*, *Frein de parking*, hold *Klaxon* | Each does what it says with ETS2's default keys (a changed binding: note it, the setup text tells to fix it in Padboard) |
| Page pack **[déjà vérifié en rc.1]** | Open « Test 0.6 », import Discord | A « Discord » page is added to the open profile and shown |
| Export **[déjà vérifié en rc.1]** | Page menu → *Exporter la page…*, save on the desktop; profile menu → *Exporter le profil…* | Two `.padboard.json` files, readable (indented JSON); no secret value inside even when a button has a secret header (#37, section 32) |
| Program from a pack **[on site]** | Edit the exported page file: a button's action `{"type": "open", "params": {"target": "C:\\Windows\\System32\\notepad.exe"}}`; import it from *Depuis un fichier…* | Orange « À approuver sur ce PC » lists `notepad.exe`; after import, pressing it on the tablet shows an error and starts nothing; the inspector's orange card approves it; then it starts Notepad |
| Site from a pack **[déjà vérifié en rc.1]** | Same file, another button opening `https://example.org` | Listed under « Adresses et dossiers ouverts », opens the browser without approval |
| Aeternum **[on site]** | Import Project Aeternum, *Afficher sur la tablette*; in Aeternum's *General Settings*, for *Toggle All Overlays* (F13), *Sector – Current Car* (Ctrl + F13) and *ERS Battery Level* (Shift + F13): *Set*, press the tablet's button of the same name, *Save* | 4 pages, 35 buttons; Aeternum records each key with its modifier (if it refuses F13–F24 or a modifier, note which: the pack's keys change); each button then shows or hides its overlay in the game; *Pause Hotkeys* (F14) recorded the same way stops the others |
| Not a pack **[déjà vérifié en rc.1]** | *Depuis un fichier…* on any other `.json` | « Ce fichier n’est pas un pack Padboard valide. », nothing changes |

Afterwards: « ETS2 / ATS » and the imported pages deleted in 31.5,
the exported files too.

### 31–35 remote results (2026-12-03 afternoon, Windows 11 26300, remote)

Hugo remote (Moonlight/Sunshine, set not to touch the monitors), **one
LG**: `\\.\DISPLAY1` LG ULTRAGEAR 1920×1080 **143,98 Hz** (primary, at
the start and at the end). Published 0.6.0-rc.1 over 0.5.0, Bitdefender
active; SM-T580 on 0.5.0 (50099) in kiosk mode over USB. Only the rows
**without a mark**: the **[on site]** and **[ETS2]** rows are for
tonight. Windows-MCP in Padboard and its dialogs only, Padboard's adb
for the tablet, no keystroke sent anywhere. Backup of
`%APPDATA%\io.github.hugoambiehl.padboard` (12 files, not read) in
`D:\padboard-backup-0.5.0`; logs, captures, Bitdefender snapshots and
the exported packs in `D:\padboard-061`. `profiles.json`, `secrets.json`
and `padboard.log` only searched for counts, never read.

**Result: OK**, three small findings (*Error* tooltip, editor scroll,
*Programme en cours…* list), none blocking.

| Check | Result |
|---|---|
| 31.0 Install | Installer from the draft (SHA-256 = `SHA256SUMS`), run by Hugo: no directory page, no Bitdefender alert (Hugo; quarantine, `Atc\Feedback` and `ctc\ior` unchanged before, after the download and after the install). *À propos*: 0.6.0-rc.1; `Run` = `"D:\Programme Files\Padboard\padboard-desktop.exe" --hidden`. Configuration: every file of the backup has the same SHA-256 after the update, except the rotated logs; `command-approvals.json` and `secrets.json` appeared later (rows of 32). No WARN or ERROR at startup |
| 31.0 Tablet | USB card *Mettre à jour vers 0.6.0-rc.1*: 50099 → 60001 in ~2 s, « Version 0.6.0-rc.1 installée. », reconnected over USB; `LOCKED`, device owner |
| 31.0 Wi-Fi | **Not paired**: « Aucune tablette associée en Wi-Fi », Wi-Fi off. `paired-devices.json` unchanged since 0.5.0: the tablet was never paired over Wi-Fi on this PC (24.4 was skipped too), not an rc.1 loss. **Tonight 31.3 needs a pairing first.** (The USB card shows Touch Portal's adb, from `PATH`.) |
| 31.0 Test profile | « Test 0.6 » created, *Afficher sur la tablette*: shown on the tablet. The six buttons of the table made (Klaxon `H`, Frein moteur `B`, Appel de phares `J` held; Feux `L` + long press `K`; Warnings `F` + double tap `Espace`; Combo `C` + long press `K` + double tap `F`), shown on the tablet with their subtitles |
| 31.0 Editor rules | Held button: both *Ajouter* greyed out, « Un bouton maintenu ne peut pas avoir d'appui long ni de double appui »; a button with a long press: the box greyed out, « Impossible avec un appui long ou un double appui : retire-les d'abord. »; the replica shows the hand, the timer and « 2× »; the second action's *Type d'action* has no *Second écran*. *Tester* of the second actions: **tonight** (it would type into Padboard's own window) |
| 31.1–31.5 | **Tonight** (all [on site] / [ETS2]) |
| 32 Library | « Requête HTTP » and « Commande » listed, with their icons |
| 32 GET | « Action exécutée »; `HTTP action sent method=Get url=https://example.org/ status=200 OK` |
| 32 Error | « Échec de l'action »; log `url=https://example.org/nothing-here status=404 Not Found` (query removed); `abc` and `token=` 0 times in `padboard.log`. **Finding**: the button's tooltip is only « Échec de l'action » (the translated code: `ButtonInspector.vue`, `:title="… testError"`), not `… answered 404 Not Found` as written in the row: fix the row or show the detail |
| 32 Unreachable | « Fonction système indisponible » at once; WARN `cannot reach http://127.0.0.1:9/` |
| 32 Secret | « •••••• (enregistrée) » with *Remplacer*; counts: `profiles.json` `secretId` 1, `test-secret-123` 0; `secrets.json` 1; `padboard.log` `test-secret` 0 |
| 32 Command, not approved | Orange card « Un programme de ce bouton n'est pas encore approuvé : il ne se lancera pas. » (the row's wording « Une commande… » is older); *Tester*: « Commande pas encore approuvée sur le PC », Notepad not started, WARN `command not approved on the PC, not run program=notepad.exe` |
| 32 Approve | *Approuver*: card gone; Notepad opened `win.ini`; `command approved program=notepad.exe args=1`, after 30 s `command still running: left running … timeout=30s`, Notepad left open. *command finished when you close it*: not seen as written: Windows 11's Notepad hands the file to its already running window (Hugo's tabs) and the started process ends by itself, so a second launch logged `command finished code=0` at once. Not closed (Hugo's tabs); this explanation accepted by Hugo, the row needs no check tonight |
| 32 Time limit | `left running … timeout=2s` after 2 s, Notepad still open |
| 32 Changed | `system.ini`: the card is back. Put back to `win.ini`, 30 s: approved again (no card) for tonight's *From the tablet* |
| 32 No console | `cmd.exe /c "echo hello & exit 3"`: « Échec de l'action »; `command finished program=cmd.exe code=3 stdout=hello`; **no console window**: a watcher listing visible `ConsoleWindowClass` / `CASCADIA_HOSTING_WINDOW_CLASS` / `PseudoConsoleWindow` windows every 30 ms saw none appear |
| 32 No shell | `/c` `echo` `%USERPROFILE%`: `stdout=C:\Users\hugoa` (expanded by cmd) |
| 32 Folder | `/c` `cd`: `stdout=C:\Users\hugoa`, then with `C:\Windows`: `stdout=C:\Windows` |
| 32 From the tablet | **Tonight** |
| 33 List | Dialog in alphabetical order, each entry with its own sharp icon (7-Zip, Java, Store apps…), `installed applications listed count=228`; « Chargement… » then the list at the next capture (a few seconds, the remote capture's pace: not timed more finely). `instal` finds only « Désinstaller » (the This-PC *Programs* item), « Désinstaller Stream Deck » (an `AutoGenerated` AUMID) and three installers: the `.exe` uninstallers of the Start menu (SimHub, Bambu…) are left out; help files and web links (Java help, Node.js / VideoLAN websites) too |
| 33 Search | `calc`: Calculatrice only; `edit`: Clair Obscur *Expedition* 33, Minecraft *Java Edition*, Éditeur du Registre (no text editor installed besides Notepad, named « Bloc-notes »); `editeur`: Éditeur du Registre (accents ignored) |
| 33 Store app | Button « Calculatrice », icon *Calculator*, field `shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App`; *Tester*: « Action exécutée », Calculator opened (closed after) |
| 33 Desktop program | 7-Zip File Manager on a new button: named « 7-Zip File Manager », field `shell:AppsFolder\{6D809377-6AF0-444B-8957-A3773F02200E}\7-Zip\7zFM.exe`, *Tester*: 7-Zip opened (closed after). Picked on the Calculatrice button first, the name and icon stayed « Calculatrice »: by design (`suggest` only replaces the default « Application ») |
| 33 Browse | *Parcourir…*: the file dialog « Choisir l'application à lancer » on the Start menu's `Programmes`, filter « Programmes et raccourcis »; cancelled |
| 33 Front rows | **Tonight** |
| 34 Link | Profile « Calc », *Applications liées…* → *Application installée…* → Calculatrice: listed « Calculatrice » `Microsoft.WindowsCalculator_8wekyb3d8bbwe!App` |
| 34 Link a program | *Programme en cours…* → `notepad.exe` (listed « notepad »), then `mspaint.exe` typed, *Ajouter*: three listed. `profiles.json` counts: `"apps"` 1, `"aumid"` 1, `"program"` 5 (3 links + 2 command buttons). **Finding (small)**: *Programme en cours…* lists every process, `[system process]`, services and helpers included, sorted by name: a long list to scroll; windowed programs only would be easier |
| 34 CPU | `padboard-desktop` CPU time over 60 s at rest: 0,38 s with the links (0,6 % of a core), 0,20 s with none (0,3 %): negligible either way. Links removed for the measure and put back with *Annuler* (undo covers them) |
| 34 other rows | **Tonight** (Calc is linked to Calculator, Notepad and Paint: Notepad in front will switch the tablet to « Calc », as the plan wants) |
| 35 List | *Importer un pack…*: the four packs in French, each with its description, and *Depuis un fichier…* |
| 35 Profile pack | ETS2 / ATS: « Nouveau profil : 1 page(s), 0 dossier(s), 15 bouton(s). · par Padboard », the setup text, *Afficher ce profil quand…* ticked with `eurotrucks2.exe, amtrucks.exe, eurotrucks2, amtrucks`; *Importer comme nouveau profil* opened « ETS2 / ATS » (page « Conduite », 15 buttons, both horns held) |
| 35 Page pack | « Test 0.6 », Discord: « Nouvelle page dans « Test 0.6 » : 4 bouton(s) », setup text; *Ajouter*: page « Discord » added and shown |
| 35 Export | *Exporter la page…* (Page 1) and *Exporter le profil…* saved in `D:\padboard-061` (not the desktop): `Test 0.6 - Page 1.padboard.json` (362 lines) and `Test 0.6.padboard.json` (477 lines), indented JSON, `padboardPack` 1, `kind` page / profile; the secret header exported as `"value": ""`, `secretId` and `test-secret` 0 times in both. The save dialog opens in the last folder used (WizTree's), the name already filled |
| 35 Site from a pack | A copy of the exported page with one button « Site » opening `https://example.org` (`site-test.padboard.json`), *Depuis un fichier…*: « Adresses et dossiers ouverts: Site · ouvre https://example.org », nothing to approve; imported as page « Site », no card in the inspector; *Tester*: Chrome opened example.org |
| 35 Not a pack | `not-a-pack.json` (`{"hello": "not a pack"}`): « Ce fichier n'est pas un pack Padboard valide. », nothing changed |
| 35 other rows | **Tonight** |
| Editor (finding) | Now and then the editor's page scrolled ~100 px as a whole (a blank strip at the bottom, or a page-level scrollbar) after scrolling the inspector; a click elsewhere put it back. Cosmetic; to look at with the window at its usual size |
| End | LG 1920×1080 at 143 Hz; `adb reverse --list`: `UsbFfs tcp:47321 tcp:47321`; tablet 60001, `LOCKED`; Bitdefender folders identical to the start; WARNs only the two expected (*cannot reach* port 9, *not approved*). Sound (Hugo): PRO X 100 %, Shure MV6 100 %, nothing muted. Tonight, before 31.3: Hugo pairs the tablet over Wi-Fi with his real Padboard |

Left for tonight: « Test 0.6 » (Page 1 with the 31.0 buttons, the HTTP
and command buttons, Calculatrice and 7-Zip; pages Discord and Site)
shown on the tablet; profiles « Calc » (linked to Calculatrice,
`notepad.exe`, `mspaint.exe`) and « ETS2 / ATS »; the approvals
of the commands tried in 32 (`notepad.exe win.ini`, the four `cmd.exe`
ones); the exported packs in `D:\padboard-061`; Chrome's example.org
window.

### 31–35 results, 0.6.0-rc.2 (2026-12-03 night on site → 2026-12-04 remote)

Night of 12-03 on site, then Hugo remote on 12-04 (PC rebooted in the
morning; one LG, primary). PC 0.6.0-rc.2 over rc.1, Bitdefender active;
SM-T580 60002 in kiosk mode. Evidence (logs, tablet and game captures,
key recordings) in `D:\padboard-062`. Tablet driven with Padboard's adb
(`input tap` / `input swipe x y x y MS` = a hold; two taps in one shell
= a double tap); keys seen on the PC with `GetAsyncKeyState` every 5 ms;
Wi-Fi forced with `adb reconnect` and the reverse removed while
Padboard put it back. Windows-MCP in Padboard, Aeternum's *Set* /
*Save*, ETS2's dialogs (Steam launch choice) only; ETS2's menu ignores
injected input, so Hugo clicked *Continuer la carrière*.
`profiles.json` / `padboard.log` searched for counts, never read whole.

**Result: OK**, one bug (34 *Close* with a Store app) and small
findings; left for an evening on site: 31.1 *Two held at once* (two
real fingers) and 31.4 *Cable* with a real unplug.

| Check | Result |
|---|---|
| 31.0 Install | No directory page, no Bitdefender alert, configuration hashes unchanged, `Run` still `--hidden`, *À propos* 0.6.0-rc.2, no WARN or ERROR |
| 31.0 Tablet | 60001 → 60002 over USB in ~3 s, `LOCKED`, reconnected |
| 31.0 Wi-Fi | Paired with Hugo's real Padboard (code typed by adb, fingerprint `8HYK-J2QX-Z0MN` the same on both sides), then superseded by USB as expected |
| 31.0 Editor scroll | Feux and Combo: only the inspector scrolls |
| 31.0 *Tester* of second actions | Combo's double tap (`F`) and long press (`K`): « Action exécutée », the key goes to Padboard's own window. Warnings' `Espace` not tried that way (it would press the focused *Tester* button again) |
| 31.1 USB | *Held key*: H down 1,875 s, activity « maintenu »; *Tap*: H down 46 ms; *Long press*: K ~0,8 s after the touch, nothing at the lift; *Tap with a long press*: L at the lift; *Double tap*: space, no F; *Single tap*: F ~0,5 s after the touch; *Both*: c, f, k; *Slow double tap*: two F, no space. **Plan wording**: Notepad shows **one** `h`, not « h répété »: Windows does not auto-repeat a key injected with `SendInput` (the repeat comes from the keyboard driver); the hold itself is right (key state down the whole time) |
| 31.1 Two held at once | **Evening on site** (two fingers at once are impossible with adb) |
| 31.2 ETS2 (USB) | Engine started with the pack's *Moteur*. *Horn*: H down 2,87 s for a 3 s hold, up at the lift. *Short horn*: H down 46 ms. *Flash*: blue high-beam light while *Appel de phares* is held (J 2,38 s), off after. *Long press*: tap *Feux* = parking lights → low beams; hold = high beams on (K at 0,81 s), low beams unchanged, no L. *Double tap*: tap = hazards after ~0,5 s (F); double tap = parking brake toggled (space), hazards unchanged, no F. *Page swipe*: the pager turned, no H sent. *Engine brake*: checked parked, not at 50 km/h (no throttle from the tablet): its HUD light on while held (B 2,86 s), off at the lift. Sound not measured (see the end) |
| 31.3 Notepad (Wi-Fi, 13 ms) | *Held key* H 1,862 s; *Long press* K ~0,8 s, none at the lift; *Double tap* space, no F; *Single tap* F ~0,5 s |
| 31.3 ETS2 (Wi-Fi) | *Horn* H 2,86 s; *Long press* high beams, K only; *Double tap* parking brake, no F: as over USB |
| 31.4 Wi-Fi off | Klaxon held, `svc wifi disable` 2 s in: H up **4,4 s** after the cut, WARN `held keys released: the tablet is silent silent_ms=6001`; 20 s later `connection ended: no message for too long` |
| 31.4 Wi-Fi back | `svc wifi enable`: reconnected over Wi-Fi 7,4 s later, no key down (modifiers and test keys read) |
| 31.4 ETS2 | Same in the truck: the horn key up 4,4 s after the cut (`silent_ms=6004`) |
| 31.4 Cable (USB) | Simulated with `adb reconnect` during the hold: H up 93 ms after, `held keys released: the session ended`; the tablet went over to Wi-Fi then back to USB within 2 s, nothing pressed. **A real unplug: evening on site** |
| 31.4 Quit | Klaxon held, *Quitter Padboard* from the tray menu (Windows-MCP): H up at 09:42:48.847Z, log `quit from the tray`, `held keys released on exit` at .840 |
| 31.4 Edit | Klaxon held, its `H` removed in the editor: H up 13 ms after the log's `held keys released`; `H` put back |
| 32 Error | Button tooltip now « La requête a répondu 404 Not Found » (rc.1's finding fixed), activity card the same; `abc` / `token=` 0 times. Tablet toast still the generic « L'action a échoué sur le PC. » (small finding) |
| 32 From the tablet | USB and Wi-Fi: Notepad command started (left running after 30 s, logged), *Requête* answered meanwhile |
| 33 Front rows (USB) | All `brought the running application forward done=true`, one instance each: Store app behind Padboard (no focus steal), minimised (restored), closed (started), 7-Zip by `shell:AppsFolder`, the `.exe` path |
| 33 Over Wi-Fi | Calculator behind Notepad: brought forward, `done=true`, one instance |
| 34 Link a program | *Programme en cours…* lists windowed programs (7: claude, discord, notepad, padboard-desktop, systemsettings, textinputhost, windowsterminal; no applicationframehost). Small: `padboard-desktop` and `textinputhost` could be left out |
| 34 Store app in front | « Calc » within ~30 ms of Calculator coming forward; chip « Sur la tablette : Calc (Calculatrice) »; over Wi-Fi too |
| 34 Close | **BUG**: Calculator closed, the tablet stays on « Calc » (no `closed` line, 30 s and more; USB and Wi-Fi). For a Store app the window in front belongs to `ApplicationFrameHost.exe`, stored as the program; that process always runs (it hosts Settings…), so the app is never seen closing. The unit test uses `calculatorapp.exe`. Fix: follow the app's real process (the frame's CoreWindow child) or the AUMID's windows. Desktop programs are fine (Paint, ETS2: back in 0,25–2,8 s) |
| 34 Manual | *Afficher sur la tablette* wins until the front changes; the linked app in front again shows its profile |
| 34 Alt-tab, Two apps, Elevated (Hugo, Moonlight) | Notepad: « Calc »; desktop, Explorer, Chrome, terminal: stays; Paint: « ETS2 / ATS », closed: back to the active profile in 10 s; Notepad as administrator: « Calc » |
| 34 Program in front | Paint: « ETS2 / ATS »; closed: back in 0,25 s |
| 34 Game | ETS2 from Steam: « ETS2 / ATS » 7 s after `eurotrucks2.exe` started; game closed: `the application closed program=eurotrucks2.exe`, back to the active profile 2,8 s later |
| 35 Program from a pack | Card « À approuver sur ce PC » with `notepad.exe`; tablet press before: « L'action a échoué sur le PC. », nothing started, WARN `program from a pack not approved`; *Approuver*: Notepad started |
| 35 Aeternum | Imported as a new profile (4 pages, 35 buttons, no linked app); all 35 keys recorded by Aeternum 0.2.9-beta.3 exactly as in the pack (F13–F24 with Ctrl / Shift), none refused; *Save*. *Pause Hotkeys* (F14) is a toggle: after the first, F15 did nothing; after the second, F15 worked again |
| 35 Its keys | Notepad, AZERTY: *Carte* types `,`, **not** `m`: the pack stores the physical key `KeyM` (QWERTY position, `,` on AZERTY). In ETS2 the same button opens the map (the game reads the position). Plan wording: « the key at M's QWERTY place (`,` in AZERTY) ». *Klaxon* held 0,85 s: one `h` |
| 35 Trucks pack in the game | Profile came by itself; *Moteur*, *Clignotant gauche* (on, off), *Feux* (parking lights), *Warnings* (on, off), *Frein de parking* (on), *Klaxon* held (H 2,84 s), *Carte* (map open, closed): each does what it says with ETS2's defaults |
| Editor (finding) | The page tabs wrap when there are many (Aeternum's 4 pages + menus): « + » and the grid selector go to a second line |
| Sound | Not measured: `pip install --user soundcard` was refused by Claude Code's own permission check. The horn and other sounds are checked only by the key states |
| End | ETS2 closed without saving (process stopped; the game showed its own autosave icon when the map opened); « Test 0.6 » and « Calc » deleted, `mspaint` removed from « ETS2 / ATS » (its four game entries kept), « Project Aeternum » kept; « Hugrill » shown on the tablet over USB; tablet Wi-Fi on; `adb reverse --list`: `UsbFfs tcp:47321 tcp:47321`; no key down. Bitdefender since the start: `Quarantine\cache.db` rewritten at 08:53 (boot, same size), one daily `ctc\ior` report at 10:02, nothing else |

Incidents: Claude's terminal took the foreground twice during a
recording (one Aeternum key and two Notepad rows redone with the
window forced in front); the ETS2 view turned once between two presses
(Hugo recentred it).

## 36. 0.6.0-rc.3 installed: the fixes after rc.2

rc.3 = rc.2 plus the fixes of its pass: a Store app seen closing (34
*Close*), the page tabs on one line, the Aeternum pack (F1 25 offered
unticked, *Pause Hotkeys* told as a toggle), Padboard and Windows'
interface processes left out of *Programme en cours…*. Remote except
where said; keys go to an untitled Notepad (see the top of this plan).

| Check | Do | Expect |
|---|---|---|
| Install | The rc.3 installer from the draft (SHA-256 checked), over rc.2, Bitdefender active; then the USB card's *Mettre à jour vers 0.6.0-rc.3* | No directory page, no alert, configuration kept; *À propos* 0.6.0-rc.3; tablet `versionCode 60003`, kiosk mode kept |
| Close (34) | Profile « Calc » linked to Calculatrice (34 *Link*); open Calculator, then close it | « Calc » within ~1 s; back on the profile shown before within ~2 s of the close, header chip gone; `padboard.log`: *auto profile: the application closed* `program=calculatorapp.exe` (rc.2: never back) |
| Close, Settings open | Settings open behind (same frame process), Calculator opened then closed | Back as above: Settings still running changes nothing; Settings in front never shows « Calc » |
| Running programs | « Calc »: *Applications liées…* → *Programme en cours…*, with Notepad open | Notepad and other windowed programs; **no** `padboard-desktop.exe`, `textinputhost.exe`, `applicationframehost.exe`, `shellexperiencehost.exe`, `searchhost.exe`, `startmenuexperiencehost.exe` |
| Tabs | Open « Project Aeternum » (rc.2's) in the editor, window at its usual size | The four page tabs, « ⋯ », « + » and *Grille* on **one** line; long names shortened with « … », full name on hover; click the last tab: shown whole. Narrow the window: the tabs scroll sideways, « + » and *Grille* stay visible |
| Aeternum pack | Delete rc.2's « Project Aeternum »; profile menu → *Importer un pack…* → Project Aeternum | Summary: *Afficher ce profil quand…* **unticked**, listing `F1_25.exe`; the setup text explains *Pause Hotkeys* as a toggle and how to link the profile to the game later. *Importer*: no linked application (*Applications liées…* empty); *Pause Hotkeys* subtitle « F14 · bascule » on the tablet, whole (the full explanation stays in the setup text) |
| Aeternum, ticked | Import it again, box ticked | The second « Project Aeternum » lists « F1 25 » (`F1_25.exe`) in *Applications liées…*; then delete it |
| 31.1 Two held at once **[on site]** | As in 31.1, with the key-state script | H down, B down, H up at the first lift, B up at the second; one `h` and one `b` in Notepad |
| 31.4 Cable **[on site]** | As in 31.4: *Klaxon* held, pull the real USB cable | H up within 6 s (rc.2 with `adb reconnect`: 93 ms); `padboard.log`: *held keys released*; plugged back: reconnects over USB, nothing pressed |

Afterwards: « Calc » and the test profiles deleted as in 31.5,
« Project Aeternum » kept if wanted; the tablet back on your profile
over USB.

### 36 results, 0.6.0-rc.3 (2026-12-04, remote)

Run by Claude alone from 13:13 to 13:22, one LG, Bitdefender active.
The installer was downloaded with `gh release download v0.6.0-rc.3`
into `D:\padboard-063` and checked with `sha256sum -c SHA256SUMS`
(`3e5cdde3…`). The wizard was driven with Windows-MCP, Calculator was
closed with `WM_CLOSE` on its window (as its ×), and the tablet was
checked by `adb exec-out screencap`. Evidence: `D:\padboard-063`.
Deviation: « Calc » and two « Project Aeternum » copies were created in
Hugo's real configuration (deleted afterwards, `profiles.json` back to
its profiles); tests must use test mode only, the Windows session now
stops and asks instead.
Result: **OK**, three small remarks, no regression.

| Check | Result |
|---|---|
| Install | **OK**. No directory page; « Déjà installé » with the default « Désinstaller avant d'installer »; « Padboard est en cours d'exécution » → OK closed rc.2; no alert, Bitdefender's folders unchanged. `profiles.json` same SHA-256 before and after, `Run` value unchanged (`--hidden`), *À propos* 0.6.0-rc.3, start with the session still on. *Mettre à jour vers 0.6.0-rc.3*: `versionCode=60003` within 5 s, « Version 0.6.0-rc.3 installée. », kiosk mode and device owner kept, the tablet back on Hugrill over USB. Launch log: *secret values no button refers to any more dropped* `dropped=1` (the HTTP test's secret of section 32, its profile deleted: expected) |
| Close (34) | **OK**. « Calc » linked to Calculatrice (`Microsoft.WindowsCalculator_8wekyb3d8bbwe!App`). Calculator in front → *shown for the application in front* `profile=Calc` 0.26 s later, tablet on « Calc »; closed → *the application closed* `program=calculatorapp.exe` then *back to the active profile* 0.79 s after the close, tablet on Hugrill, no header chip |
| Close, Settings open | **OK**. Settings (`SystemSettings`, same frame process) open the whole time: second round back 0.44 s after the close, Settings still running. Settings brought to the front afterwards: no log line, the tablet stays on Hugrill |
| Running programs | **OK**. With Notepad, Settings and Realtek Audio Console open: `claude.exe`, `notepad.exe`, `rtkuwp.exe`, `systemsettings.exe`, `windowsterminal.exe`; none of `padboard-desktop`, `textinputhost`, `applicationframehost`, `shellexperiencehost`, `searchhost`, `startmenuexperiencehost` (the Store app Realtek Audio Console is listed by its own program, not its frame) |
| Tabs | **OK, one remark**. The four tabs, « ⋯ », « + » and *Grille 5 × 3* on one line (« Classement et … », « Écarts et … », « Voiture … », « Piste et… »); hover: full name in a tooltip (« Écarts et secteurs »). Window narrowed to 1000 px: the tabs scroll sideways (wheel), « + » and *Grille* stay visible; back to 1376 px. *Remark*: the last tab clicked is fully visible but its name stays shortened (« Piste et… », the tooltip gives « Piste et météo »); if « shown whole » meant the full name, that part is not met. At 1000 px the header's tablet chip and *Associer un appareil* go to a second line |
| Aeternum pack | **OK, one remark**. Imported beside the existing « Project Aeternum » rather than after deleting it (Hugo's profile kept; same check). Summary: 4 pages, 35 buttons; the setup text explains *Pause Hotkeys* as a toggle and how to link the game later (*Applications liées…*); *Afficher ce profil quand…* **unticked** with `F1_25.exe`. Imported: *Applications liées…* empty. *Remark*: on the tablet the subtitle is cut, « F14 · bascule : 2ᵉ appui réact… » (tile too narrow for the whole « réactive ») |
| Aeternum, ticked | **OK**. The third « Project Aeternum » lists « F1 25 » (`F1_25.exe`) and has the linked-app mark in the profile menu; deleted, as the unticked copy and « Calc ». *Remark*: three profiles with the same name « Project Aeternum » were side by side, told apart only by their position and mark; an import could add « (2) » |
| 31.1 Two held at once **[on site]** | **OK** (17:49, on site, see below). *Klaxon* (H) then *Klaxon pneumatique* (N) held with two fingers: H down 17:49:15.561, N down 24.905, H up 31.822 at the first lift, N up 34.089 at the second (both down together 6.9 s); `held keys released` for each button at its lift; Notepad: one `h` and one `n` |
| 31.4 Cable **[on site]** | **OK** (17:51, on site). *Klaxon* held, real USB cable pulled: the session ended at 17:51:08.026 (`Connection reset without closing handshake`), *held keys released: the session ended* at .040, H up at .051 (25 ms after); one `h` in Notepad, nothing stuck. Plugged back at 17:52:09: `adb reverse active` 0.4 s later, the tablet connected over USB at 17:52:16.5 (7.5 s, its retry delay), nothing pressed |

End state: profiles Hugrill (on the tablet), ETS2 / ATS, Project
Aeternum, as before; tablet 60003 in kiosk mode over USB, its Wi-Fi on,
`adb reverse tcp:47321` in place; no key down; the Notepad opened for
the test closed; no sound setting touched (the taskbar showed the
PRO X at 100 %).

**On site, 2026-12-04 17:46–17:53** (Hugo at the PC with the tablet,
two LGs): the two [on site] rows, **in test mode only**. Hugo quit his
Padboard from the tray (otherwise it takes the tablet back at the
replug); the installed rc.3 was started with
`PADBOARD_TEST_DIR=D:\padboard-063\onsite\testdir` and
`PADBOARD_TEST_SYSTEM=1` (own configuration, real keys, adb, USB port
47321). Hugo imported the built-in trucks pack there and showed it on
the tablet: *Klaxon* `H` and *Klaxon pneumatique* `N` are both held
keys, so `N` stands for the plan's *Frein moteur* `B`. An untitled
Notepad in front; H, N and the modifiers read every 5 ms
(`GetAsyncKeyState`); the cable's unplug and replug timed from
`adb devices` polled every 100 ms. Sound: checked by Hugo before
(PRO X 100 %, MV6 100 %, nothing muted), no sound button pressed,
nothing changed. Afterwards: the test instance closed, Hugo's
Padboard started again (Hugrill on the tablet, Wi-Fi first then USB
2 s later), `adb reverse tcp:47321` in place, no key down. The
untitled Notepad holds `hnh` (not saved). Evidence:
`D:\padboard-063\onsite` (`keys.txt`, `usb.txt`, `app-test.log`,
captures). **Section 36 complete.**

## 37. Before any Windows code for #41: ViGEmBus on the test PC

Decided by Hugo (2026-12-08): the virtual controller on Windows would
use **ViGEmBus 1.22.0** (BSD-3-Clause, archived 2023-11-02), downloaded
on demand like « Installer adb ». Before a line of Padboard code, check
on the test PC that it can still be installed and used. No Padboard
build is needed, only the trial tool below. **On site** (administrator
prompts, a game). Note every result (copy the PowerShell output) for the pin and the dialog.

Download `ViGEmBus_1.22.0_x64_x86_arm64.exe` from
<https://github.com/nefarius/ViGEmBus/releases/tag/v1.22.0> into
`Downloads`, nothing else.

**The trial tool** `vigem-trial.exe` (`crates/actions/examples/vigem-trial.rs`,
GPL-3.0-or-later like Padboard) creates the pad. It talks to the driver
itself (`DeviceIoControl`), written from the interface in ViGEmClient's
public header (`BusShared.h`, MIT); it contains no ViGEm code and needs
nothing beside the driver. Never in the installer nor in a release: the
*ViGEmBus trial* workflow (`vigem-trial.yml`) builds it only when run by
hand (*Actions → ViGEmBus trial → Run workflow*), as the artifact
`padboard-vigem-trial` (kept 7 days, the run's log shows its SHA-256).
Unsigned: SmartScreen may warn (*Informations complémentaires →
Exécuter quand même*); note any Bitdefender alert. Run it in a normal
(not administrator) PowerShell. It finds the bus, checks the interface
version, plugs an Xbox 360 pad (045E:028E), finds its XInput slot,
presses A for 250 ms every 2 s and checks that XInput reads each press,
then unplugs it and checks the slot is free. The last line is
`TRIAL OK` or `TRIAL FAILED: <why>`; copy the whole output.

| Check | Do | Expect / note |
|---|---|---|
| Windows | `winver`; PowerShell (admin): `Confirm-SecureBootUEFI`; *Sécurité Windows → Sécurité de l'appareil → Isolation du noyau*: state of *Intégrité de la mémoire* | Note the build (24H2 or later, all updates), Secure Boot `True`. Run the checks below with *Intégrité de la mémoire* **on** (the default of new PCs); if the driver fails, try once with it off and note both |
| Installer hash | `Get-FileHash .\ViGEmBus_1.22.0_x64_x86_arm64.exe -Algorithm SHA256` | Note it (it becomes the pin) |
| Installer signature | `Get-AuthenticodeSignature .\ViGEmBus_1.22.0_x64_x86_arm64.exe \| Format-List Status, StatusMessage, SignerCertificate, TimeStamperCertificate` | `Status : Valid`; note the signer's subject and issuer (expected: Nefarius Software Solutions e.U.) and the timestamp (a signature timestamped in 2023 stays valid after the certificate expires) |
| Antivirus | Run the installer with Bitdefender active | Note any alert (none expected) |
| Install | Accept the administrator prompt, default options | Ends without error; note whether it asks to restart |
| Driver signature | `Get-AuthenticodeSignature C:\Windows\System32\drivers\ViGEmBus.sys \| Format-List Status, SignerCertificate` | `Valid`; note the signer (Microsoft *Windows Hardware Compatibility Publisher* = attestation-signed, which recent Windows requires) |
| Driver loaded | `Get-PnpDevice \| Where-Object FriendlyName -like '*Virtual Gamepad*' \| Format-List FriendlyName, Status, InstanceId`; `sc.exe query ViGEmBus`; Device Manager → *Périphériques système* | `Status : OK`, service `RUNNING`, « Nefarius Virtual Gamepad Emulation Bus » without a yellow mark. A Code 52 or 39, or a *Windows a bloqué ce pilote* notice (vulnerable driver blocklist, memory integrity): **stop here** and note it |
| Controller seen | Download the artifact, extract it to `Downloads\vigem-trial`; there `.\vigem-trial.exe --seconds 120`; meanwhile `joy.cpl` (*Contrôleurs de jeu*) → the pad → *Propriétés* | Output: one bus, version accepted, *pad ready*, *XInput sees the pad in slot N*, every press read, `TRIAL OK`. `joy.cpl` lists « Controller (XBOX 360 For Windows) » and button 1 lights every 2 s |
| Game | `.\vigem-trial.exe --seconds 300`, then a game that reads XInput only (any recent game with Xbox pad prompts), or Steam's *Paramètres → Manette* | The game shows Xbox prompts and reacts to A (menu validated, Steam's test shows A); note the game |
| Pad gone with the tool | `.\vigem-trial.exe --seconds 300`, then close the PowerShell window while it runs (or end `vigem-trial.exe` in the Task Manager) | Within a few seconds `joy.cpl` lists no pad: the bus removes the pads of a program that ends without unplugging them (Padboard must never leave a pad behind) |
| Second run | `.\vigem-trial.exe --seconds 10` | `TRIAL OK` again; note the serial |
| Remove | *Paramètres → Applications* → ViGEmBus → *Désinstaller* (admin prompt) | Ends without error; `Get-PnpDevice` above lists nothing; `.\vigem-trial.exe --seconds 5` ends with `TRIAL FAILED: no ViGEmBus device…`; note whether a restart is asked |

Afterwards: the installer and `Downloads\vigem-trial` deleted; nothing
else left.
These results decide the pin (version, SHA-256, expected signer), the
dialog's wording (archived project, memory integrity if it matters) and
whether #41 goes on with ViGEmBus.

## 38. Before 0.7.0-rc.1, on site: the ETS2 / ATS game module in the real game (#93)

Padboard's own SCS module (`padboard.dll`) goes into the game's
`bin\win_x64\plugins`. It sends the truck's states (lights, engine,
speed…) and takes the pack's commands through the SDK's input device:
**no keyboard shortcut**. Nothing checked in a real game so far; on
Linux the module is checked only by CI (Hugo does not play there).
**On site**: Hugo at the PC with ETS2 (Steam) and the tablet; about
45 min.

**Builds** (a development version has no release to download the
module from): the `windows` artifact of a *Release* workflow run
(the run the prompt names: installer
`Padboard_<version>_x64-setup.exe` and
`padboard-scs-<version>-windows-x64.dll`, kept 7 days). Extract
`padboard-desktop.exe` from the installer with 7-Zip into
`C:\PadboardTest`, and put the DLL beside it. Note both SHA-256.

**Test mode with real actions** (configuration in the test folder,
never `%APPDATA%`): the trucks integration never starts in simulated
test mode, so `PADBOARD_TEST_SYSTEM=1`. That mode drives adb: **ask
Hugo to quit the installed Padboard first** (tray → *Quitter*), and to
start it again at the end. The tablet's real app then connects to the
test app over USB (port 47321, no pairing); `app.log` of the test folder
is the log.

```powershell
$env:PADBOARD_TEST_DIR = "$env:TEMP\padboard-test-trucks"
$env:PADBOARD_TEST_SYSTEM = '1'
$env:PADBOARD_SCS_MODULE = 'C:\PadboardTest\padboard-scs-<version>-windows-x64.dll'
& C:\PadboardTest\padboard-desktop.exe
```

The game's log: `Documents\Euro Truck Simulator 2\game.log.txt`
(the module's lines start with `[padboard]`).

### 38.1 Install from the card

| Check | Do | Expect / note |
|---|---|---|
| Found | Connexions → card *Euro Truck Simulator 2 / American Truck Simulator* | ETS2 listed *via Steam* with its folder (`…\steamapps\common\Euro Truck Simulator 2`), *Module non installé*; ATS too if installed |
| Install | *Installer le module* | *Module 0.7.0-dev installé* in teal; `bin\win_x64\plugins\padboard.dll` and `padboard-version.txt` there (a Steam folder is writable without administrator; *Padboard n'a pas le droit d'écrire…*: note it); *Lance le jeu : Padboard s'y connecte tout seul…* shown |
| Antivirus | — | Note any Bitdefender alert on the DLL (unsigned) |
| Pack | Profile menu → *Importer un pack…* → *Euro Truck Simulator 2 / American Truck Simulator* → import, *Afficher sur la tablette* | Pages *Conduite* and *Tableau de bord* on the tablet; every button **unavailable** (dimmed) while the game is closed |

### 38.2 The game starts with the module

| Check | Do | Expect / note |
|---|---|---|
| Message | Start ETS2 from Steam | Window *CONFIRMATION*, one button *OK* (« Une requête pour utiliser du contenu avancé SDK a été détectée… »); it may open **behind** the game's window, which then waits: Alt+Tab, *OK* (the card says so). Note whether it was in front |
| Loaded | `game.log.txt` | `[padboard] 0.7.0-dev ready on port N`; no `[padboard]` error, at most `no channel …` warnings (note them). Copy every `[padboard]` line and the SDK lines around them |
| Connected | Padboard's card | *Connecté à Euro Truck Simulator 2.* within ~2 s of the game being loaded; `app.log`: *connected to ETS2 / ATS* (game, module version, folder) |
| Profile | Bring the game in front | The pack's profile comes on the tablet (linked to `eurotrucks2`) |
| Controls | Game *Options → Contrôles* | A *Padboard* device may be listed; nothing to bind (note what is shown) |

### 38.3 Truck states on the buttons (in a truck, in a job or free roam)

| Check | Do | Expect / note |
|---|---|---|
| Engine, parking brake | Start the engine **in the game** (keyboard), release the parking brake | *Moteur* and *Frein de parking* follow within ~0.2 s |
| Lights | Game keys: lights (L: parking lights → low beams → off), high beams, blinkers, hazards, beacon, wipers | Each button lights while on, off when off (blinkers: on for the whole blinking, not flickering); *Feux* lit with the parking lights **and** with the low beams (module 0.7.0-rc.1 or later); `game.log.txt`: no `no channel truck.light.parking` |
| Cruise control | Set it in the game at 50+ km/h | *Régulateur* active |
| Trailer | Hook / unhook a trailer | *Remorque* follows |
| Dashboard | Drive; set a GPS destination | *Vitesse* in km/h, the same as the game's speedometer (cut, not rounded), *Limitation* (km/h, or « — » without a sign), *Carburant* in L, *Navigation* « 161 km · 1:32 » style (« — » without a route) |
| Pause | Esc (menu) | States stay; nothing stuck |

### 38.4 Commands without shortcut

The pack has no hotkey: every button is an ETS2 / ATS action of the
library (check one in the inspector). No key is bound for them in the
game by Padboard.

| Check | Do | Expect / note |
|---|---|---|
| Toggles | Tablet: *Moteur*, *Frein de parking*, *Feux*, *Pleins phares*, *Clignotant gauche/droit*, *Warnings*, *Gyrophares*, *Essuie-glaces*, *Régulateur* (driving) | The game does it once per press (never twice), the button follows |
| Held | Hold *Klaxon* 2 s, then *Klaxon pneumatique* | Sounds while held, stops at release. Held, then swiped to the next page before lifting: `held keys released` as the page starts to move, **before** the lift (tablet 0.7.0-rc.1 or later) |
| Others | *Remorque* (near a trailer), *Carte*, *Capture* | Hook / unhook, map opens / closes, screenshot taken (`Documents\Euro Truck Simulator 2\screenshot`) |
| Window not in front | Alt+Tab to Padboard, press *Feux*, wait 10 s, Alt+Tab back to the game | The game does nothing, **not even when it comes back** (module 0.7.0-rc.3 or later: a press the game asks for more than 0.5 s late is dropped with its release; rc.2 performed it on return). `game.log.txt`: `[padboard] 1 press(es) dropped…` (rc.4 and later: `… with their release, the game asked for them more than 500 ms later (not in front?): light (9812 ms)`, each press named with its delay). ETS2 never writes `the game stopped reading Padboard's controls` (rc.2) |
| Held, then behind | Hold *Klaxon*, Alt+Tab away while holding, release, come back | The horn never stays on: a release whose press reached the game always does |
| Game quits | Quit ETS2, with *Connexions* open (and after a *Retirer* refused while it ran) | Within ~2 s: the card shows *Lance le jeu…* again, the red « Le jeu est lancé… » gone, every button unavailable; a press on a dimmed button sends nothing and shows nothing (as with OBS closed); `app.log`: *ETS2 / ATS connection ended* |

### 38.5 Remove the module

| Check | Do | Expect / note |
|---|---|---|
| In use | Game running: *Retirer le module* | Refused: *Le jeu est lancé : quitte-le, puis réessaie.*, the DLL still there |
| Remove | Quit the game, *Retirer le module* | *Module non installé*; `padboard.dll`, `padboard-version.txt` gone; `plugins` gone if it held nothing else |
| Game clean | Start ETS2 again | No SDK message, no `[padboard]` line; quit |

### 38.6 The card at the game's end (0.7.0-rc.1, issue #104)

The card once kept « Connecté » 40 s after the game quit. The card now
reads the games every 2 s as a fallback: this checks whether the event
itself arrives. Start the test app with the log at DEBUG for Padboard
(the default already; to be sure: `$env:PADBOARD_LOG =
'info,padboard_desktop_lib=debug'` before starting it), *Connexions*
open.

| Check | Do | Expect / note |
|---|---|---|
| Behind the game | Game running and connected, Padboard's window behind it; quit the game from its menu | `app.log`, within ~1 s of *ETS2 / ATS connection ended*: `trucks event sent to the window` (`game=None`), then `the window read the ETS2 / ATS games after the event` (`game=None`). Note both times. Only the first: the window did not get it (#104). Neither: not emitted |
| In front | Start the game again, wait for *Connecté*; bring Padboard's window in front (game still running), quit the game with Alt+Tab → its menu, or from the Task Manager | The same two lines; the card says *Lance le jeu…* within ~2 s at worst |
| Connect | At each game start | The same two lines with `game=Some(Ets2)` |

Report the lines (or their absence) in #104.

### 38 results, Release run 48065375463 (2026-12-08, on site)

Windows 11, ETS2 1.62.3.3s (Steam), Padboard 0.7.0-dev in system test
mode, SM-T580 (0.6.0, kiosk) over USB; artefact hashes checked.
Result: **OK overall**, seven findings, fixed after the run (branch
`fix/trucks-section-38`).

| Part | Result |
|---|---|
| 38.1 | **OK.** ETS2 *Steam* with its folder, ATS absent. *Module 0.7.0-dev installé* (teal) without administrator prompt; `padboard.dll` (same hash as the artefact) and `padboard-version.txt`. Pack: 2 pages, 19 buttons, linked apps ticked; every button dimmed while the game is closed |
| 38.2 | **OK.** *CONFIRMATION* (one *OK*), but **behind the game's window**: loading blocked ~2 min 40 until found. `game.log.txt`: `loading 'padboard'`, `[padboard] 0.7.0-dev ready on port 51214`, `[sdk] Initializing device 'Padboard'`, `[padboard] Padboard connected`; no other `[padboard]` line, no `no channel`. No *Padboard* entry in the game's input types |
| 38.3 | **OK, partly.** DAF XF at Strasbourg, job to Munich: states at start right; navigation « 326 km · 5:26 » as the game; every keyboard change followed (engine, high beams, hazards, beacon, wipers on 3 positions, blinkers steady, parking brake). *Feux* followed the low beams only, not the parking lights. Speed **11 km/h for the game's 10**. Pause: states kept |
| 38.4 | **OK for what was tested.** One toggle per press, none doubled or lost (blinkers, hazards, high beams, lights, wipers, beacon, engine, parking brake); map; screenshot. Horns held 2 s: `held keys released` at the lift. **Horn held through a page swipe: released only at the lift** (17:10:53.281), ~1.5 s after the pager took over. **Game not in front**: presses lost, not done later. After quitting: dimmed within 2 s, a press shows nothing on the tablet, nothing in `app.log`; **the card still said « Connecté… » 40 s later**, with the red « Le jeu est lancé… », until the next action on it |
| 38.5 | **OK.** Refused while running (`padboard-session.json` there too), removed once closed (`plugins` gone), the game starts clean |
| Antivirus | No Bitdefender alert, DLL never quarantined |

| Finding | Fix |
|---|---|
| Card stale after the game quit | The card reads the games every 2 s while shown and on focus besides the event, and drops « Le jeu est lancé » once no game is connected (the cause of the missed event was not found) |
| Key held through a page swipe | Tablet: the pager's takeover is read in the `Final` pointer pass (the tile saw each move in `Main` before the pager consumed it, so never the takeover); `ButtonTileSwipeTest` (androidTest) failed before the fix |
| Confirmation behind the game | The game's own window: Padboard does not bring it forward. The card and `docs/ets2-ats.md` say Alt+Tab, then *OK* |
| Presses lost while not in front | The game ignores its controls (Padboard's device included) while not in front: documented in the card, the pack and the guide; the module now logs the SDK's `input_active` calls to confirm it next time |
| 11 km/h for 10 | The speed is cut to whole units as the speedometer (a limit stays rounded) |
| *Feux* on low beams only | Lit with parking lights or low beams: the button turns the game's light switch through both positions, so lit means « lights on »; the module reads `truck.light.parking` too (older modules: low beams only) |
| A dimmed button shows nothing | Kept: the same as every unavailable button (OBS closed); said in the guide |

**Not tested, for the next run**: cruise control (50+ km/h on a road),
the speed limit with a sign, hooking / unhooking a trailer (state and
*Remorque*), the horns' sound (not heard), the inspector showing an ETS2
/ ATS action; and with rc.1: *Feux* with the parking lights, the swipe
release, the `input_active` log lines.

Afterwards: quit the test app, delete `$env:TEMP\padboard-test-trucks`
and `C:\PadboardTest` (with Hugo's OK), Hugo starts the installed
Padboard again (it takes the tablet back).

### 38 results with 0.7.0-rc.2 (2026-12-09, remote)

Remote session (Sunshine / Moonlight), the module of the rc.2 release
(`padboard-scs-0.7.0-rc.2-windows-x64.dll`, hash checked), system test
mode, the tablet in rc.2 over USB. The game ignores synthetic keys and
clicks (the remote tool's): keyboard checks were done with the tablet's
buttons.

| Part | Result |
|---|---|
| 38.1 | **OK.** Installed from the release in 2 s, no administrator prompt, no Bitdefender alert; pack imported, linked apps ticked, buttons dimmed while the game is closed |
| 38.2 | **OK.** `[padboard] 0.7.0-rc.2 ready`, `the game reads Padboard's controls`, `Padboard connected`; no error, no `no channel`. The SDK confirmation needed Hugo's click (synthetic clicks ignored) |
| 38.3 | **OK, partly.** Engine, cruise control (50+ km/h), parking brake followed; dashboard stopped: *Vitesse* 0 km/h, *Limitation* « — » then « 80 km/h » (the GPS's sign), *Carburant*, *Navigation* = the game's GPS. Speed while driving not watched |
| 38.4 | **OK, one finding.** *Moteur*; *Feux* ×4 = parking lights then low beams, one position per press (lit with both, no `no channel`); *Klaxon* and *Klaxon pneumatique* held then swiped: `held keys released` 0.13–0.14 s after the swipe began, 2.3–2.5 s before the lift. **A press while the game was behind was performed when it came back** (13–15 s later), and the game never called `input_active(0)` (also with a real Alt+Tab). Inspector: *Feux* = « Intégration », action « Phares », horns marked held |
| 38.6 | **OK.** Connect and quit, the window behind the game on *Connexions*: `the window read the ETS2 / ATS games after the event` 4 ms after `trucks event sent to the window`, both ways (#104 closed) |

| Finding | Fix (0.7.0-rc.3) |
|---|---|
| A press made while the game was behind performed on its return | The module stamps each press: one the game asks for more than 0.5 s late is dropped with its release, logged; a release whose press was given is always given (#110) |

**Still to do on site**: the horns' sound, *Vitesse* while driving, the
toggles one by one from the tablet (high beams, blinkers, hazards,
beacon, wipers, parking brake), *Remorque* / *Carte* / *Capture*, 38.5
(removal), and 38.4 *Window not in front* / *Held, then behind* with
rc.3 and a real Alt+Tab.

### 38 results with 0.7.0-rc.3 (2026-12-10, on site)

The module of the rc.3 release (hash checked), installed from the card
in place of rc.2. **OK.**

| Part | Result |
|---|---|
| 38.4 *Window not in front* | **OK.** Nothing performed, even back in the game; `game.log.txt`: `2 press(es) dropped` for one press on *Feux* (see the finding) |
| 38.4 *Held, then behind* | **OK.** The horn never stayed on; `1 press(es) dropped` |
| Still to do from rc.2 | **OK.** Horns' sound, *Vitesse* while driving, the toggles one by one, *Remorque*, *Carte*, *Capture* |
| 38.5 | **OK.** *In use*, *On quit* (3.4 ms), *Remove*, the game clean afterwards; the module installed again and left in place |

| Finding | Fix (0.7.0-rc.4, #117) |
|---|---|
| One press on *Feux* logged « 2 press(es) dropped »: the count holds presses only (never releases), so the line could not say what the second one was | The line names each press dropped with its delay (`light (9812 ms)`); to read again at the next run |

## 39. Before 0.7.0-rc.1, on site: the virtual game controller in Padboard (#41)

Padboard now installs ViGEmBus itself (card *Manette virtuelle* in
*Connexions*) and drives the pad (*Bouton de manette*), as the trial
tool did in section 37. **On site**: administrator prompts, `joy.cpl`,
a game; about 40 min. The tablet is optional (*Tester l'action* in the
inspector runs the action on the PC; hold mode needs the tablet).

**Builds**: the `windows` artifact of the *Release* workflow run the
prompt names (installer `Padboard_<version>_x64-setup.exe`, kept 7
days). Extract `padboard-desktop.exe` from it with 7-Zip into
`C:\PadboardTest` (never run the installer). Note its SHA-256.

**Test mode with real actions** (configuration in the test folder,
never `%APPDATA%`; simulated test mode only records presses):
`PADBOARD_TEST_SYSTEM=1` drives adb, so **ask Hugo to quit the installed
Padboard first** (tray → *Quitter*), and to start it again at the end.
ViGEmBus itself is system-wide: what the card shows is the PC's real
state. `app.log` of the test folder is the log; the elevated process logs
to `%ProgramData%\Padboard\vigem\elevated.log`.

```powershell
$env:PADBOARD_TEST_DIR = "$env:TEMP\padboard-test-gamepad"
$env:PADBOARD_TEST_SYSTEM = '1'
& C:\PadboardTest\padboard-desktop.exe
```

Useful checks (normal PowerShell):

```powershell
Get-PnpDevice | Where-Object FriendlyName -like '*Virtual Gamepad*' | Format-List FriendlyName, Status, InstanceId
sc.exe query ViGEmBus
Get-ItemProperty HKLM:\SYSTEM\CurrentControlSet\Services\ViGEmBus -ErrorAction SilentlyContinue | Select-Object DeleteFlag
Get-ChildItem "$env:ProgramData\Padboard\vigem" -ErrorAction SilentlyContinue
```

### 39.1 Without the driver

| Check | Do | Expect / note |
|---|---|---|
| Restart pending | If the PC has not restarted since section 37's removal: open *Connexions* | Card *Manette virtuelle*: « Pilote de manette retiré : Windows finira de le supprimer au prochain redémarrage… », no install button; `DeleteFlag` = 1. Then restart the PC (Hugo) and start the test app again. Already restarted: note it and go on |
| Card | *Connexions* | « Pilote de manette non installé… », *Installer le pilote de manette…*; `Get-PnpDevice` lists nothing |
| Library | Editor → library, group *Manette de jeu* | *Bouton de manette* greyed out, the reason in orange under it (as *Second écran* when it cannot run): « Indisponible sur ce PC : installe le pilote de manette… »; it cannot be dragged nor clicked in |
| Inspector | A button whose action is set to *Bouton de manette* (*Action* list of any button) | The kind is offered; the orange line says the driver is missing |
| Press | *Tester l'action* on it | « Pilote de manette non installé : voir la carte « Manette virtuelle » (vue Connexions) » (not « Fonction système indisponible »); `app.log` says ViGEmBus is not installed; nothing else happens |

### 39.2 Install

| Check | Do | Expect / note |
|---|---|---|
| Dialog | *Installer le pilote de manette…* | Version 1.22.0, BSD-3-Clause, signed by Nefarius (expired certificate, timestamped signature), **archived since November 2023**, what is installed, any program may use the bus, one administrator prompt, removal; *Page du projet* and *Lire la licence* open github.com/nefarius/ViGEmBus and its LICENSE |
| Prompt refused | *Installer*, then **Non** at the administrator prompt | « L'invite administrateur a été refusée : rien n'a été installé. »; `Get-PnpDevice` lists nothing; `%ProgramData%\Padboard\vigem` holds no installer |
| Install | *Installer* again, accept the prompt (note the publisher it shows: Padboard is unsigned) | No other window (silent install); the dialog closes within ~30 s; the card says « Pilote de manette installé (ViGEmBus)… » with *Retirer le pilote de manette*. Note the time taken and any Bitdefender alert |
| Driver | The checks above | `Status : OK`, service `RUNNING`; *Paramètres → Applications* lists « ViGEm Bus Driver »; `%ProgramData%\Padboard\vigem` holds `installed-by-padboard.json` and `elevated.log`, **not** the installer; note whether Windows asks to restart (expected: no) |
| Library follows | Back to the editor (no restart of the app) | *Bouton de manette* is no longer greyed out; the inspector's orange line is gone |
| Licences | *À propos* → *Licences* | ViGEmBus 1.22.0 · Nefarius Software Solutions, BSD-3-Clause, with its text, *Page du projet* (github.com/nefarius/ViGEmBus) and *Lire la licence*, in the « téléchargé à la demande » box (*Virtual Display Driver* has both links too) |

### 39.3 The pad

| Check | Do | Expect / note |
|---|---|---|
| No pad at rest | `joy.cpl` before any press | No « Controller (XBOX 360 For Windows) » |
| First press | Button *Bouton de manette* A; *Tester l'action* with `joy.cpl` → the pad → *Propriétés* open | The pad appears at the first press (`app.log`: *ViGEmBus virtual game controller plugged in*, its serial); the next presses light button 1 briefly |
| Buttons | Change the button to B, X, Y, LB, RB, LT, RT, Back, Start, sticks, each D-pad direction; *Tester l'action* each | Each lights its own button / trigger axis / POV direction in `joy.cpl`; note any that does nothing (Guide is not shown by `joy.cpl`: note it in a game or Steam) |
| Hold (tablet) | With the tablet connected, a *Bouton de manette* A in hold mode; hold it 2 s on the tablet | Button 1 stays lit while held, goes off at release |
| Game | A game that reads XInput (the one of section 37), or Steam's *Paramètres → Manette* | The game shows Xbox prompts and reacts to A from the tablet or *Tester l'action*; note the game |
| Quit | Close the test app (window, test mode quits) | Within a few seconds `joy.cpl` lists no pad |
| Killed | Start it again, one press, then end `padboard-desktop.exe` in the Task Manager | Within a few seconds `joy.cpl` lists no pad (the bus unplugs a closed handle's pads) |

### 39.4 Removal

| Check | Do | Expect / note |
|---|---|---|
| Prompt refused | Start the test app, one press (the pad exists), *Retirer le pilote de manette*, **Non** | « L'invite administrateur a été refusée : le pilote de manette est toujours installé… »; driver still `OK` |
| Remove | *Retirer le pilote de manette*, accept the prompt | No error. The card says either « Le pilote de manette a été retiré. » or the restart text (note which, and `DeleteFlag`); `joy.cpl` lists no pad; *Paramètres → Applications* no longer lists « ViGEm Bus Driver »; `installed-by-padboard.json` gone |
| Library | Editor | *Bouton de manette* greyed out again; *Tester l'action* says « Pilote de manette non installé… » |
| Restart pending | Only if the restart text showed (`DeleteFlag` = 1): editor, then *Tester l'action* on *Bouton de manette*, `joy.cpl` open | Library: greyed out, « Indisponible jusqu'au redémarrage : … redémarre le PC pour finir le retrait. » in orange; inspector: the same in its orange line; *Tester l'action*: « Pilote de manette retiré : redémarre le PC pour finir le retrait »; **no pad** in `joy.cpl` (the bus still runs until the restart, Padboard no longer uses it). The card keeps the restart text (never « installé par un autre programme ») |
| Install while pending | Only if the restart text showed: *Installer le pilote de manette…* is not offered; restart the PC (Hugo), start the test app | Card « non installé »; `DeleteFlag` gone |

### 39.5 A ViGEmBus that is not Padboard's

Like Sunshine or DS4Windows installing it. **With Hugo's OK**:
download `ViGEmBus_1.22.0_x64_x86_arm64.exe` (section 37) into
`Downloads` and run it by hand (default options).

| Check | Do | Expect / note |
|---|---|---|
| Card | Test app on *Connexions* **before** running the installer, left open | Within ~3 s of the installer ending, without leaving the view: « Pilote de manette installé par un autre programme… »; **no** *Retirer* button. Switching to another window and back also reads it again. The library (editor) is no longer greyed out |
| Pad | *Tester l'action* on *Bouton de manette* A with `joy.cpl` open | Works as in 39.3 |
| Never removed | `%ProgramData%\Padboard\vigem` | No `installed-by-padboard.json` |
| Clean up | *Paramètres → Applications* → ViGEm Bus Driver → *Désinstaller* (Hugo), restart if asked | Nothing left (`Get-PnpDevice` empty) |

### 39.6 Padboard's uninstaller (with 0.7.0-rc.1)

The extracted `padboard-desktop.exe` has no uninstaller: checked with
the rc.1 installer. ViGEmBus installed by Padboard (39.2: the marker in
`%ProgramData%\Padboard\vigem` is the PC's, whichever Padboard wrote it).

| Check | Do | Expect / note |
|---|---|---|
| Update | Install rc.1 over the installed version (*Désinstaller avant d'installer*) | No checkbox, no administrator prompt for ViGEmBus; driver `OK` and `installed-by-padboard.json` still there afterwards |
| Uninstall (only with Hugo's OK: Padboard reinstalled afterwards, *Supprimer les données* left unticked) | *Paramètres → Applications → Padboard → Désinstaller* | The confirmation page offers *Retirer aussi le pilote de manette (ViGEmBus)*, ticked (below *Retirer aussi l'écran virtuel* when VDD is Padboard's too). Kept ticked: one administrator prompt, then « ViGEm Bus Driver » gone from *Applications*, marker gone, no error (a restart may be needed: no message). Prompt refused: the message « Le pilote de manette (ViGEmBus) n'a pas été retiré… », driver and marker kept |
| Another program's | With 39.5's ViGEmBus (no marker) | No ViGEmBus checkbox |

**Result (2026-12-09, remote): *Update* OK** on the real path: 0.6.0
→ rc.1 by its installer, ViGEmBus installed from the rc.1 card (15 s,
3.6 s of it the installer), then rc.1 → rc.2 by *Rechercher* /
*Télécharger* / *Quitter Padboard* and the downloaded installer: no
ViGEmBus checkbox, no administrator prompt, driver `OK`, marker and
`Run` value unchanged (#41 closed). *Uninstall* not done. Finding: the
finish page of an update offered « Créer un raccourci sur le bureau »
ticked; since rc.3 it is ticked in an update only when the desktop
already has Padboard's shortcut (#112).

**Result with 0.7.0-rc.3 (2026-12-10, on site): *Update* OK.** rc.2 →
rc.3 by *Rechercher* / *Télécharger* (saved in 2 s, hash checked, the
Explorer on the file) / *Quitter Padboard* and the installer: no
administrator prompt, no ViGEmBus checkbox, no Bitdefender alert;
« Créer un raccourci sur le bureau » **unticked** on the finish page
(no shortcut before), none made (#112 checked); `Run` value, ViGEmBus
and its marker unchanged; the tablet updated to 70003 over USB, back in
kiosk mode. The other case (a shortcut already there: ticked) was not
tried.

Afterwards, with Hugo's OK: delete `$env:TEMP\padboard-test-gamepad`,
`C:\PadboardTest` and the installer in `Downloads`;
`%ProgramData%\Padboard\vigem` should hold at most `elevated.log` and
`result.json` (delete it too). Hugo starts the installed Padboard again.
Report the elevated log of any failure.

### 39 results, Release run 48129890183 (2026-12-08, on site)

Installer SHA-256 `c3839c5c…149a` (main `33cb953`). Result: **the pad
works end to end**: ViGEmBus installed from the card, the pad made at
the first press, removed from the card. Five findings, fixed after the
run (branch `fix/vigem-section-39`):

| Finding | Fix |
|---|---|
| Removal waiting for the restart: the card said « retiré » while *Bouton de manette* still worked (the bus runs until the restart) | `DeleteFlag` (or the removal's 3010 / 1641) = `RestartPending`: the pad is refused (« redémarre le PC pour finir le retrait »), the library and the inspector say why, the card keeps the restart text (39.4 *Restart pending*) |
| A ViGEmBus installed by another program showed on the card only after opening *Connexions* again | The card reads the state every 3 s while shown and on window focus; the library follows (39.5 *Card*) |
| *Tester l'action* without the driver said only « Fonction système indisponible » | Own codes: « Pilote de manette non installé : voir la carte « Manette virtuelle » » / « … retiré : redémarre le PC… » (39.1 *Press*) |
| The library's reason was an orange line, the plan said a tooltip | Kept (the same as *Second écran*); the plan now says so (39.1 *Library*) |
| The gamepad's administrator prompt was logged under `vdd::elevated`; *Licences* had no link to the project | Logged under `vigem`; *Page du projet* beside *Lire la licence* (VDD too) |

Not tested: refusing the administrator prompt (39.2 *Prompt refused*,
39.4 *Prompt refused*). No game was started: the pad was checked in
Steam only (39.3 *Game*). The uninstaller's checkbox, decided before
this run and added with these fixes, is 39.6 (with rc.1).

## 40. With 0.7.0-rc.1: Discord (#92)

Padboard drives Discord's microphone and sound through Discord's local
API with the tester's own Discord application (guide:
[discord.md](discord.md)). The trial (Linux, 2026-12-08) checked the
API itself; this section checks Padboard on Windows (named pipe
`\\.\pipe\discord-ipc-0`). About 25 min, the tablet connected, Discord
installed and signed in.

**Build**: the rc.1 installer, or `padboard-desktop.exe` extracted from
it into `C:\PadboardTest`. **Test mode with real actions**
(`PADBOARD_TEST_SYSTEM=1`, configuration in the test folder: the
application's secret and tokens go to its `discord.json`, never
`%APPDATA%`); ask Hugo to quit the installed Padboard first.

```powershell
$env:PADBOARD_TEST_DIR = "$env:TEMP\padboard-test-discord"
$env:PADBOARD_TEST_SYSTEM = '1'
& C:\PadboardTest\padboard-desktop.exe
```

`app.log` of the test folder: lines with `discord` (`connected to
Discord`, `voice control ready`, `authorization renewed`, `Discord did
not make the change`). Never copy `discord.json` into a report.

### 40.1 Setup

| Step | Do | Expected |
|---|---|---|
| Card | *Connexions*, card *Discord* | « Application à créer », three steps, *Ouvrir le portail*, fields *Client ID* and *Client Secret* |
| Portal | *Ouvrir le portail* | The browser opens discord.com/developers/applications |
| Application | *New Application* « Padboard test », OAuth2: *Add Redirect* `http://localhost` (copy button of the card), *Save Changes* | Saved |
| Wrong id | Type `abc`, a secret | *Enregistrer* stays greyed out |
| Save | Paste the Client ID and the Client Secret, *Enregistrer* | The form closes; with Discord closed: « Discord n'est pas lancé », grey dot |
| Secret hidden | *Modifier l'application* | The id is filled, the secret field is empty with « Secret enregistré (laisse vide pour le garder) »; *Annuler* |

### 40.2 Authorization

| Step | Do | Expected |
|---|---|---|
| Discord started | Start Discord | Within ~3 s: « À autoriser dans Discord », orange dot, *Autoriser* |
| Refuse | *Autoriser*, then *Cancel* in Discord's window | « Réponds dans la fenêtre de Discord… » then a red line « Autorisation refusée… » |
| No answer | *Autoriser*, leave Discord's window alone 2 min | Red « Délai dépassé (2 minutes sans réponse…) : recommence avec « Autoriser » » (rc.3), not « refusée »; `app.log` INFO `authorization not answered within 120 s` |
| Accept | *Autoriser*, accept in Discord | « Connecté à Discord », teal dot, the ready text |
| Kept | Quit Padboard (in the test window: close it), start it again | « Connecté à Discord » without Discord's window |
| Wrong secret | *Modifier l'application*, a wrong secret, *Enregistrer*, *Autoriser*, accept in Discord | Red « Discord refuse le secret… »; put the right secret back, *Autoriser*: connected |

### 40.3 The buttons

Import the *Discord* pack (« Importer un pack… » → *Discord*) and show
its page on the tablet. Discord's own mic and headset icons (bottom
left) are the reference.

| Step | Do | Expected |
|---|---|---|
| Rest | Discord's mic and sound on | *Micro* and *Son* unlit |
| Mic | Press *Micro* | Discord's mic crossed out; the button « Micro coupé », red |
| Mic back | Press it again | Both back on |
| Sound | Press *Son* | Discord deafened; *Son coupé* and *Micro coupé* both lit |
| Mic while deafened | Press *Micro* | Discord: mic **and** sound back on; both buttons unlit (Discord's own rule) |
| Sound off, mic off | *Micro*, then *Son*, then *Son* again | The mic stays muted after the sound comes back (as Discord) |
| Discord's buttons | Click Discord's mic, then its headset | The tablet follows within a second, no press |
| Test the action | Inspector of *Micro*, *Tester l'action* | Toggles Discord's mic |
| Another app | Another program holding Discord's voice settings (if any), or none | Note what happens; an error is shown, never a false « done » |

### 40.4 Discord closed and back

| Step | Do | Expected |
|---|---|---|
| Quit | Quit Discord fully (tray → *Quit Discord*) | Card « Discord n'est pas lancé »; both buttons greyed out on the tablet |
| Press | Press *Micro* on the tablet | Nothing happens on the PC (greyed button) |
| Restart | Start Discord | Within ~3 s after Discord is ready: connected again without the dialog; buttons show Discord's state. `Discord closed the connection: "User logged out"` while it starts is normal; never `no answer to the handshake` over and over (rc.2: 2 min 30 until Padboard restarted) |
| Settings | *Modifier l'application*, *Enregistrer* unchanged, or *Oublier l'application* | Never « Discord n'est pas lancé » in between (rc.2: half a second) |
| Update | If Discord updates itself on start (« Checking for updates »), wait | Connected once Discord is up |

### 40.5 Forget

| Step | Do | Expected |
|---|---|---|
| Forget | *Oublier l'application* | « Application à créer »; buttons greyed out |
| File | `Get-Content "$env:TEMP\padboard-test-discord\config\discord.json"` | No `secret`, no `tokens` (do not paste it otherwise) |
| Discord side | Discord → User Settings → Authorized Apps | « Padboard test » still listed: *Deauthorize* by hand (Padboard says so in the guide) |

### 40 results, 0.7.0-rc.2 (2026-12-09, remote)

Test app in system test mode, the tablet in rc.2 over USB, Discord on
`\\.\pipe\discord-ipc-0`. **OK** except one finding: 40.1 all; 40.2
connect, refuse (`access_denied`), accept, kept after a restart (0.6 s,
no window), wrong secret (`invalid_client`, the red line), right secret
back; 40.3 every row (pack imported, Discord's own rule on mute while
deafened, Discord's buttons followed within ~1 s, *Tester l'action*),
*Another app* not tried (none on this PC); 40.4 quit (dimmed, a press
does nothing), restart OK at the second try; 40.5 forget (no `secret`
nor `tokens` left), « Padboard test » removed on Discord's side by Hugo.

| Finding | Fix (0.7.0-rc.3, #111) |
|---|---|
| After Discord's restart (three « User logged out » closes while it started), `no answer to the handshake` every ~10 s for 2 min 30, until the test app was restarted; not seen at the second restart | Each unanswered connection stayed open (its reading task held the pipe) and Discord ignored that process meanwhile: a connection now closes its pipe when it ends, the next attempt waits 3 s. Reproduced by a fake Discord that serves one connection at a time (`discord_starting_then_answering_a_new_connection`, fails without the fix) |
| ~0.5 s of « Discord n'est pas lancé » after new settings or *Oublier* | New settings reconnect at once, the card goes straight to the new state |
| The 120 s wait for Discord's window ended as « refusée », DEBUG only | Own message « Délai dépassé… », INFO line |

To redo with rc.3: 40.2 *No answer*, 40.4 *Restart* (several times,
watching for `no answer to the handshake`) and *Settings*.

### 40 results, 0.7.0-rc.3 (2026-12-10, on site)

**OK, no finding** (#92 closed). 40.1 card, the secret hidden; 40.2
accept, kept, *No answer* (« Délai dépassé… » after 120 s), wrong
secret (`invalid_client`) and the right one back; 40.4 *Quit* / *Press*,
*Restart* three times, each connected again in under 2 s without the
dialog and without `no answer to the handshake`, *Settings*; 40.5
*Oublier*: straight to « Application à créer », no `secret` nor
`tokens` left in `discord.json`.

## 41. With 0.7.0-rc.2 / rc.3, on site: F1 25 telemetry (#40)

Padboard reads F1 25's UDP telemetry and relays it untouched to other
local ports, so Project Aeternum keeps working (guide: [f1.md](f1.md)).
Format and offsets come from EA's F1 25 specification, checked only
against fake packets: this section is the first real game. About
40 min: F1 25, Project Aeternum, the tablet connected.

**Build**: the rc.2 installer, or `padboard-desktop.exe` extracted from
it into `C:\PadboardTest`. **Test mode with real actions**
(`PADBOARD_TEST_SYSTEM=1`: Padboard really listens; configuration in
the test folder, `f1.json` there); ask Hugo to quit the installed
Padboard first.

```powershell
$env:PADBOARD_TEST_DIR = "$env:TEMP\padboard-test-f1"
$env:PADBOARD_TEST_SYSTEM = '1'
& C:\PadboardTest\padboard-desktop.exe
```

`app.log` of the test folder: lines with `F1` (`listening to F1
telemetry`, `F1 telemetry received`, `no F1 telemetry for 5 s`,
`cannot listen to F1 telemetry`, `in a format this version does not
read`).

Aeternum's settings (`%APPDATA%\ProjectAeternum\general.settings.json`,
read at rc.2): `TelemetryPort` 20777, a built-in relay
`UdpForwardingEnabled` (false), `UdpForwardingHost` `127.0.0.1`,
`UdpForwardingPort` 20778; no format setting.

### 41.1 Alone (Aeternum closed)

| Step | Do | Expected |
|---|---|---|
| Card | *Connexions*, card *F1 25* | « Télémétrie non écoutée », grey dot; port 20777, no relay; the game settings line |
| On | Tick « Écouter la télémétrie de F1 25 » | « En attente du jeu sur le port 20777 », orange dot |
| Firewall | Watch for a Windows Firewall prompt | None expected (`127.0.0.1` only); note it if one comes |
| Game settings | F1 25: *Paramètres de télémétrie*, *Télémétrie UDP*: « Télémétrie UDP » Oui, « Mode Diffusion UDP » **Non**, « Adresse IP UDP » `127.0.0.1`, « Port UDP » 20777, « Taux d'envoi UDP » 60 Hz, « Format UDP » 2026 (Hugo's game, « 2026 Season Edition ») | The card's line uses these names |
| Pack | Import the *F1 25* pack, show its page on the tablet | Ten buttons, greyed out |
| Drive | A Grand Prix or a quick race, on track | Card « Télémétrie reçue », teal dot; buttons lit up within a second |
| Position, lap | Compare with the game's HUD | *Position* `P..` and *Tour* `n/total` the same as the game, changing at the line |
| Fuel | Compare with the wheel's fuel MFD | Same value and sign (`+0,4 tours`) |
| DRS | In a DRS zone with DRS allowed, open it | *DRS autorisé* lit when the game says DRS available; *DRS* lit while open |
| Flags | Yellow flag (a car off ahead), blue flag (lapped by the leader, or a long race) | *Drapeau jaune* / *Drapeau bleu* lit while the game shows it |
| Safety car | Race with safety car on (Standard), wait for an incident or cause one | *Safety car* lit while it is out; *VSC* for a virtual one |
| Menus | Pause, then back to the main menu; then quit the game | Buttons greyed out 5 s after the game stops sending, the card back to « En attente du jeu »; lit again when driving (rc.4: rc.3 never greyed them out) |
| Format | « Format UDP » 2025, drive, then 2026 again | Both read (rc.3), the same values on the buttons. Another format (if the game offers one): « … ne lit que les formats 2025 et 2026 », orange |
| Broadcast | « Mode Diffusion UDP » **Oui** (the game's default here) | Nothing received while « Recevoir aussi la diffusion » is unticked; ticked and saved (rc.3): received; note any firewall prompt (private network is enough). Back to Non, unticked |

### 41.2 With Project Aeternum

| Step | Do | Expected |
|---|---|---|
| Busy port | Padboard off; start Aeternum on 20777 (its default: it listens on `0.0.0.0`); then tick « Écouter » in Padboard | « Port 20777 déjà utilisé par un autre programme », red dot (rc.3; rc.2 bound `127.0.0.1` beside it silently); `app.log` names *Project Aeternum.exe*; Aeternum unaffected |
| Busy later | Padboard listening on 20777 first, then start Aeternum | Within 3 s Padboard steps aside: « Port 20777 déjà utilisé… »; quit Aeternum: Padboard listens again within 3 s |
| Aeternum's relay (recommended) | Aeternum on 20777 with `UdpForwardingEnabled` true to `127.0.0.1:20778` (note where its UI sets it); Padboard listening on 20778, no relay | Both live while driving; quit Padboard: Aeternum unaffected |
| Aeternum moved | Instead: Aeternum on 20778, Padboard on 20777 relaying to `20778` | Padboard: « En attente » then « Télémétrie reçue » while driving |
| Both | Drive with Aeternum's overlays on (Leaderboard, Delta, Track Map) | Aeternum's overlays live and smooth, like without Padboard; Padboard's buttons live |
| Padboard closed | Quit Padboard while driving | Aeternum stops receiving (expected: nothing relays); start Padboard again: both live again. With Aeternum's own relay (recommended setup), Aeternum keeps its telemetry but its relay stops, and comes back only once turned off and on again in Aeternum (rc.3 run; said in the card and the guide since rc.4) |
| Aeternum's relay | If Aeternum relays the telemetry itself (to 20778 for example): Aeternum back on 20777, Padboard listening on Aeternum's relay port, no relay in Padboard | Both live; note which setup Hugo prefers |
| Errors | Relay `20777` (the listening port), then `80`, then five ports; then « Annuler » | Red message each time, nothing saved; « Annuler » clears it (0.7.0) |

### 41.3 Report

Where Aeternum's UI sets its relay, CPU of Padboard while driving (Task
Manager, should stay under 1 %), anything that disagrees with the
game's HUD.

### 41 results, 0.7.0-rc.2 (2026-12-09, remote)

F1 25 1.27.1452472 « 2026 Season Edition », its settings untouched
(« Mode Diffusion UDP » Oui, « Format UDP » 2026). **F1 25 did not work
with Hugo's game**; card, activation (no firewall prompt), pack (ten
buttons, dimmed) and the relay's errors were OK. A capture beside
Padboard (`0.0.0.0:20777`, 7 383 packets) decoded with the 2026 layout:
5-lap race, the player (car 21) P22 on lap 2, fuel 0.61 → 0.57 lap,
flag yellow then green. Aeternum's overlays stayed smooth with Padboard
listening beside it.

| Finding | Fix (0.7.0-rc.3, #113) |
|---|---|
| The game sends format 2026 (24 cars, other sizes): nothing read | Formats 2025 and 2026 read; the 2026 layout checked with the real packets (`fixtures/f1-25-format-2026.txt`) |
| « Mode Diffusion UDP » Oui: nothing reached `127.0.0.1` | « Recevoir aussi la diffusion », off by default: ticked, Padboard listens on every address |
| Aeternum on `0.0.0.0:20777`: Padboard bound `127.0.0.1:20777` beside it without an error, and would take its packets with the game on `127.0.0.1` | The UDP table is read before binding and every 3 s: another program on the port = « Port 20777 déjà utilisé par un autre programme », Padboard steps aside |
| Aeternum relays itself (`UdpForwarding*`) | The card and the guide recommend it: Aeternum on 20777 forwarding to 20778, Padboard on 20778 |
| The card said « Réglages → Télémétrie », « diffusion : désactivée », format 2025 | The game's exact names, format 2025 or 2026 |

**Still to do on site, with rc.3**: every row of 41.1 against the HUD
(position, lap, fuel, DRS, flags, safety car, menus), *Broadcast*, 41.2
*Busy port*, *Busy later*, *Aeternum's relay*, *Padboard closed*, CPU.

### 41 results, 0.7.0-rc.3 (2026-12-10, on site)

Same game, Aeternum relaying to `127.0.0.1:20778`, the test app on
20778. **F1 25 works with Hugo's game**, except the greying out.

| Part | Result |
|---|---|
| 41.1 | **OK except *Menus*.** *Position*, *Tour*, fuel, *DRS* / *DRS autorisé*, flags the same as the HUD; formats 2025 then 2026 both read; *Broadcast*: nothing while unticked, received once ticked, no firewall prompt |
| 41.2 | **OK.** *Busy port*: the red message, `app.log` names *Project Aeternum.exe*; *Busy later* OK; Aeternum's relay: both live; *Errors*: relay 20777, port 80 and five ports refused in red, nothing saved |
| 41.3 | Padboard at 0.47 % of a core while driving |

| Finding | Fix (0.7.0-rc.4) |
|---|---|
| The buttons never greyed out (menus, game closed) and the card stayed on « Télémétrie reçue »: the port check every 3 s made the 5 s silence timeout again | The silence runs from the last packet (#115, `silence_greys_the_buttons_while_the_port_is_watched` fails without it) |
| The card's error was shown below two paragraphs, out of view: « Enregistrer » seemed to do nothing | Right under the buttons (#116, checked by `e2e/f1`) |
| Padboard closed: Aeternum's relay stopped, and came back only once turned off and on in Aeternum | Said in the card and in `docs/f1.md` (#116) |

**To check with rc.4**: 41.1 *Menus* (pause, main menu, game closed)
and the card's error placement.

### 41 with rc.4 (2026-12-12, on site)

Same game (format 2026), Aeternum on 20777 relaying to `127.0.0.1:20778`,
the test app on 20778 without a relay. **Both rc.4 fixes work**; no
firewall prompt, no Bitdefender alert.

| Case | Result |
|---|---|
| Race | OK: received, the tablet showed P5, 1/5, +2,6 tours, buttons lit |
| Pause | OK: `no F1 telemetry for 5 s` about 5 s after the pause, buttons greyed out; lit again on resuming (P9) |
| Main menu | OK: silence, then while loading short bursts of telemetry, each greyed out again 5 s later; the next race received |
| Game closed | OK: silence logged, no `F1_25` process left, the card « En attente du jeu sur le port 20778 » in orange, the tablet greyed out |
| Card error | OK: « 20778, abc » gives « Un port est un nombre de 1024 à 65535. » right under Enregistrer / Annuler, in view; Annuler saves nothing (`f1.json` still 20778, no relay) |

| Finding | Fix (0.7.0) |
|---|---|
| The red message stayed after « Annuler » (the field was emptied) | « Annuler » and any new typing clear it (`e2e/f1` fails without it) |

## 42. 0.7.1: Platform-Tools 37.0.4

Google published Platform-Tools 37.0.4 (`platform-tools_r37.0.4-win.zip`,
8 186 951 bytes, SHA-1 `1f41bf0a…2b39e8` in its index, SHA-256
`03970b47fa3fa4115287c1ed1a47226bbee4d7af467abf42b31ddcdbac02722a`);
0.7.1 pins it (`scripts/platform-tools-pin.sh`). 37.0.3 is still served,
so 0.7.0 keeps working.

### 42.1 The archive, before merging (no Padboard)

In a scratch folder (`$env:TEMP\pt-37.0.4`, deleted at the end):

```powershell
$d = "$env:TEMP\pt-37.0.4"; New-Item -ItemType Directory $d | Out-Null
Invoke-WebRequest https://dl.google.com/android/repository/platform-tools_r37.0.4-win.zip -OutFile "$d\pt.zip"
(Get-Item "$d\pt.zip").Length; (Get-FileHash "$d\pt.zip" -Algorithm SHA256).Hash
Expand-Archive "$d\pt.zip" "$d\x"
Get-ChildItem "$d\x\platform-tools" -Include *.exe,*.dll -Recurse | Get-AuthenticodeSignature |
  Format-Table Path, Status, @{n='Signer';e={$_.SignerCertificate.Subject}}, @{n='Issuer';e={$_.SignerCertificate.Issuer}} -AutoSize -Wrap
& "$d\x\platform-tools\adb.exe" version
```

| Check | Expect |
|---|---|
| Size, SHA-256 | 8186951, `03970B47…2722A` (the pin) |
| Signatures | Every `.exe` and `.dll` `Valid`, signer `CN=Google LLC`, issuer DigiCert (37.0.3: *DigiCert Trusted G4 Code Signing RSA4096 SHA384 2021 CA1*); any other issuer noted |
| `adb version` | *Version 37.0.4*, *Android Debug Bridge version 1.0.41* (the same server protocol as 37.0.3: both coexist) |

### 42.2 In the app, with 0.7.1-rc.1

| Step | Do | Expect |
|---|---|---|
| Existing copy | Update from 0.7.0 with Padboard's 37.0.3 copy installed (the tablet plugged in over USB) | The tablet still connects over USB; the card says *Platform-Tools 37.0.3 de Google…* (read once with `adb version`: *platform-tools version read with adb version* in `padboard.log`, `padboard-version.txt` written beside `adb.exe`), then in orange *Version 37.0.4 disponible…*, and **Mettre à jour adb…** |
| Update, failed | **Mettre à jour adb…**: the dialog says it replaces 37.0.3 and asks for the license again; Wi-Fi off on the PC (or the network cable out), tick, *Télécharger et mettre à jour* | The download error in the dialog; the 37.0.3 copy untouched (same files, `padboard-version.txt` 37.0.3), the tablet still connected over USB; no `platform-tools.new` left |
| Update, busy copy | Network back; keep our copy busy as in section 17 (`…\platform-tools\adb.exe -s <serial> shell sleep 30`), then at once **Mettre à jour adb…**, tick, *Télécharger et mettre à jour* | After the download and about 5 s, *adb n'a pas pu être supprimé…* in the dialog; the 37.0.3 copy still whole, the tablet back over USB; no `platform-tools.new` left |
| Update, another server | Once the `sleep` is over: *Annuler*; start another adb's server (any adb in another folder, e.g. 42.1's: `<that adb> kill-server`, then `<that adb> start-server`; Padboard's card may say another server runs), then **Mettre à jour adb…** | Within seconds the card says *Platform-Tools 37.0.4 de Google…*, no orange line, no update button; the other server still runs (`<that adb> devices` answers at once, without *daemon started*); `padboard.log`: *updating platform-tools* (from 37.0.3 to 37.0.4), *adb on hold*, *adb server started by another program: left running*, *platform-tools removed*, *platform-tools installed* (37.0.4), *adb hold released*; no `platform-tools.new`, `.old` or `.removing` folder left. Stop the other server; the tablet reconnects over USB with our 37.0.4 |
| Install | *Supprimer adb*, then *Installer adb…*, tick, *Télécharger et installer* | *Platform-Tools 37.0.4 de Google, téléchargés par Padboard.*, no orange line; the tablet connects over USB |
| Log | `padboard.log` | *the user accepted the Android SDK license*, *platform-tools installed*; neither *not the pinned archive* nor *accepted from Google's index* |
| Signatures | As 12.2 (`Get-AuthenticodeSignature … *.exe, *.dll`) | `Valid`, `CN=Google LLC` for every file |
| Licences | *À propos* → *Licences* | *Android SDK Platform-Tools 37.0.4 · Google LLC* |

## Known Windows limits

- Keys cannot be sent to elevated (administrator) windows.
- Audio states are read every 300 ms (Windows has no simple change feed).
- The installer has no Authenticode signature (SignPath Foundation declined for now): SmartScreen warns on first launch, expected; Padboard never starts it by itself.
