# Second screen (#20): design

Status: **reviewed by Hugo on 2026-11-27**, decisions in section 10.
Target: 0.5. Inputs: issue #20 (idea, license review, decision of
2026-11-27) and the throwaway prototype on branch `proto/mirror` (step 1,
Linux → SM-T580 over USB, measured 2026-11-26).

## 1. What the user gets

A new kind of button, **"Second écran"**. Pressing it on the tablet turns
the tablet into a display of the PC; touches act as the mouse. A long
press on a volume key of the tablet (or stopping it from the PC) brings the
grid back. One install only: everything is in Padboard, or downloaded by
Padboard on demand (the Windows virtual display driver), free and open
source.

## 2. Order of delivery, order of construction, releases

### Delivery

Each step is usable on its own and ships behind the same button.

| Step | What | Needs |
|---|---|---|
| 1 | **Mirror on Windows**, no driver: the tablet shows one of the PC's monitors | Capture + encoder on Windows, stream, tablet screen |
| 2 | **Virtual screen on Linux**: an extra monitor through the ScreenCast portal's `VIRTUAL` source (GNOME: `AvailableSourceTypes` = 7, no driver) | Portal session, GStreamer pipeline |
| 3 | **Touch as mouse**, both systems | Input back from the tablet; injection on each OS |
| 4 | **Extended screen on Windows** with Virtual Display Driver, downloaded and installed on demand | Download + checks + elevated install, monitor on/off |

The Linux mirror (a monitor that exists) comes for free with step 2 (the
same portal, `MONITOR` source), and the Windows mirror stays available
after step 4 for users who refuse the driver.

### Construction

The order of delivery does not change, but the code is built from the
common parts outwards, so that everything except the Windows capture is
tested on the development PC first:

1. **Common plumbing**: protocol (capability, offer, stop), the stream
   connection and its ticket, flow control, the USB peer check
   (section 4), the tablet's decoder and screen. Tested with a **test
   pattern source** on the PC (moving bars, a frame counter, a clock:
   latency readable on a photo), then with the **Linux source**
   (portal + GStreamer) on this PC and the SM-T580.
2. **Windows capture** (Desktop Duplication + Media Foundation), plugged
   into the same plumbing: step 1 for the user.
3. Linux virtual screen (step 2), then touch as mouse (step 3).
4. VDD (step 4), only after the checks on Windows (section 7).

### Releases

- **0.5.0-rc.1**: steps 1 to 3.
- **A later 0.5 rc**: step 4 (VDD), after Hugo's checks on Windows.

## 3. Capture and encoding

Common target, from the prototype: **H.264, 1728×1080, 60 fps, CBR
8–12 Mbit/s, no B-frames, a key frame every 2 s**, constrained baseline or
main profile, level ≤ 4.2. 1728×1080 keeps the tablet's 16:10 shape under
the decoder limit (section 5). A PC monitor of another shape (16:9) is
scaled to fit with bars; the virtual monitors (steps 2 and 4) are created
at 1728×1080, so no bars.

### Windows

- **Capture**: Desktop Duplication (`IDXGIOutputDuplication`, DXGI 1.2,
  Windows 8+). It gives a D3D11 texture per change, the dirty rectangles
  and the cursor shape separately; it works for any output, including an
  IddCx virtual monitor (step 4). Windows.Graphics.Capture is the
  alternative (yellow border on Windows 10 unless 2104+, needs WinRT
  activation); Desktop Duplication first, WGC only if Duplication fails
  on some GPU (hybrid laptops: duplication must run on the adapter that
  owns the output).
- **Scale + colour conversion**: on the GPU, D3D11 video processor
  (`ID3D11VideoProcessor`) BGRA → NV12 at the target size.
- **Encoder**: Media Foundation's H.264 encoder MFTs, part of Windows:
  the GPU vendor's hardware MFT (NVENC, Quick Sync, AMF) when present,
  else Microsoft's software H.264 encoder. Low-latency mode
  (`CODECAPI_AVLowLatencyMode`), CBR, GOP 120, no B-frames. Hardware MFTs
  are asynchronous (event-driven): one encoder thread.
- **Cursor**: composited into the frame by us (Duplication gives it apart).
- Everything through the `windows` crate already in use (MIT/Apache-2.0).
  Patents: the H.264 encoders are licensed with Windows.
- **Built first** (2026-11-28), the simple path, to measure: Desktop
  Duplication of output 0 of the default adapter, fitted and converted
  to NV12 **on the CPU** (`picture.rs`), Microsoft's **software** H.264
  MFT. Measured on Hugo's PC (Windows test plan, section 20: Ryzen 7
  5800X, RTX 4060, 2026-11-28): **15–19 frames/s on a 60 fps video for
  80 % of one core**, acks p90 60 ms; and after the first lock the
  stream ended (the lost duplication was kept when making a new one
  failed), then every start failed with `MF_E_BUFFERTOOSMALL` (a first
  frame carrying only a pointer update left the picture empty).
- **Now** (2026-11-29, `screen/windows/`): the device is made on the
  card that shows the main monitor (`capture.rs`: the output at the
  virtual desktop's origin, found among all adapters; video support
  when the card has it). Its **video processor** scales into the fit
  (black bars from the background colour) and converts BGRA → NV12
  BT.601 limited range (`convert.rs`); the pointer is painted on a copy
  of the captured picture, row by row (`picture::pointer_rows`, shared
  with the CPU path). The card's **hardware MFT** (`encoder.rs`, listed
  with `MFTEnum2` for the adapter's LUID: NVENC, Quick Sync, AMF),
  asynchronous, D3D11-aware (`IMFDXGIDeviceManager`), takes the NV12
  textures (a ring of `ENCODER_AHEAD + 2`); its events (need input,
  have output) are read by a thread of its own, which sends the frames.
  Fallbacks, logged: the software MFT fed with the GPU's picture read
  back; the CPU conversion when the card has no video processor; the
  software MFT takes over if the hardware one fails or gives nothing
  for 1 s. A lost duplication is dropped and made again with growing
  waits (100 ms → 1 s, the thread attached to the input desktop first,
  as Microsoft's sample does), the last picture repeated meanwhile, at
  the monitor's new size if it changed; only a removed device ends the
  stream. The first frame of each duplication is always copied, and the
  software encoder refuses a picture of the wrong size. Logged: the
  launch line *second screen encoders* (card, GPU conversion, hardware
  encoders, software encoder), the pipeline chosen at each start, the
  duplication's mode and the first picture's size and format, the
  encoder's negotiated types and buffer sizes. Touches: `SendInput`
  absolute on the virtual desktop (`MOUSEEVENTF_VIRTUALDESK`), through
  the fit of the current duplication. Type-checked on the Linux PC
  against `x86_64-pc-windows-msvc` (a scratch crate around the module;
  the desktop crate itself cannot be checked there: `ring` needs MSVC),
  built and unit-tested by CI's Windows job (software encoder, GPU
  conversion and pointer on WARP when the runner's card has no video
  support, hardware encoder skipped without one). Windows test plan,
  section 22. The pointer: on the test PC (section 22.1) Windows' own
  pointer is in the captured picture and no dot was seen (so the
  duplication presumably reports it hidden; not logged), kept; a PC whose capture leaves it
  out gets it drawn with its real shape: `GetFramePointerShape`
  (monochrome with its inverting pixels, colour with alpha, masked
  colour; `picture::PointerShape`, tested on Linux), painted at the
  shape's top-left (the hotspot is already in the position); on the
  GPU only the pixels under it are read back and written into the
  canvas, on the CPU path on the BGRA copy before the conversion. The
  dot stays until Windows gave a shape. To check on a PC whose capture
  leaves the pointer out, and that a PC like the test one does not get
  it twice (logged at DEBUG, *pointer shape*). Section 22.1: a 60 fps video at 20–23 frames/s, CPU and
  encoder nearly idle. Measured in section 23 (`screen/pace.rs`, a
  DEBUG line every second): the screen gave ~60 pictures/s, but the
  loop answered the hardware encoder's input request only after
  `AcquireNextFrame` returned, so ~48 pictures/s were replaced while it
  waited, and NVENC, which outputs frame N when N+1 goes in, got late
  too (latency 67 ms instead of 16.6). The loop now waits on what holds
  a picture back (a credit, the encoder's request), woken by either,
  then takes the newest picture with a zero timeout: 60.0 fps on the
  same PC. `PADBOARD_SCREEN_AHEAD` (1–8, default 2) stays as a test
  setting for other GPUs' encoders.

### Linux

- **Capture**: xdg-desktop-portal **ScreenCast** (PipeWire), as in the
  prototype; `VIRTUAL` source for step 2, cursor embedded, persist mode 2
  with a restore token so the consent dialog shows once.
- **Encoder**: **GStreamer** through `gstreamer-rs` (MIT/Apache-2.0
  bindings, the system's libgstreamer, LGPL-2.1+):
  `pipewiresrc ! vapostproc ! vah264enc` (VA-API, measured 23.6 ms p50,
  low CPU). Fallback when VA-API H.264 encoding is missing (some drivers
  or distributions build it out): **VP8** with `vp8enc` (libvpx,
  BSD, royalty-free; measured 31.1 ms p50, ~1.2 cores), decoded in
  hardware on the SM-T580. `x264enc` (GPL-2.0+, patent-encumbered, in
  plugins-ugly) is not used.
- The `.deb` depends on `gstreamer1.0-pipewire`, `-plugins-base` and
  `-plugins-good` (VP8), all on an Ubuntu desktop already, and only
  recommends `gstreamer1.0-plugins-extra` (the `va` plugin on Ubuntu
  26.04+; `-bad` before, +121–144 MiB, never a dependency). Checked at
  run time: a missing element gives a clear message, never a crash.
- **Built** (`screen/portal.rs`, `zbus` already used by the desktop):
  `CreateSession`, `SelectSources` (`VIRTUAL`, cursor embedded, persist
  mode 2), `Start`, `OpenPipeWireRemote`, each answer awaited on its
  `Request` (watched before the call, 2 min for the user to answer).
  The restore token is kept owner-only in `screen-cast-token` (each one
  is good once: the new one replaces it). The virtual monitor takes the
  stream's size from the caps after `pipewiresrc` (1728×1080 for the
  SM-T580, `max-framerate` 60). Starting runs on a blocking thread
  outside the sessions lock, in its own task; a second press while the
  dialog is open is ignored. On by default since the 0.5.0-rc.1 work
  (`ScreenSupport`: greyed out in the library with the reason when it
  cannot run); where the portal has no `VIRTUAL` source, a `MONITOR`
  source is mirrored (scaled with black bars, touches mapped back),
  and the library says it is a mirror.
- Wayland and X11 GNOME, KDE Plasma: the portal works on all three; the
  `VIRTUAL` source is GNOME (mutter) and KDE 6 only. Elsewhere: mirror
  only, said so.

### Test pattern source

A third source, in the desktop crate, for construction and tests: frames
drawn by us (bars moving one step per frame, frame number, PC clock in
milliseconds), encoded by the same encoder as the Linux source. It needs
no portal and no consent, so it also runs in test mode and in e2e tests.

### Damage-driven frames

Both systems send a frame only when the screen changes (GNOME: ~10 fps
while scrolling by hand in the prototype). The SM-T580's decoder keeps
one frame inside, so the **last change would stay invisible until the next
one**. The PC therefore repeats the last captured frame (encoded again,
tiny P-frame) one frame time after the last change, once. A static screen
then costs nothing.

Built with `pipewiresrc keepalive-time=500`: the last picture is sent
again every 500 ms while the screen is still (also what lets a key frame
asked for on a still screen arrive). Faster repeat, once, after a change:
to decide with the tablet (remaining 4).

## 4. Transport and who may connect

### Choice: a second WebSocket, same port, same TLS

| Option | For | Against |
|---|---|---|
| A. Inside the existing session (binary messages) | Nothing new to open | Head-of-line blocking: pings, button states and presses wait behind video; one outbox for both |
| **B. A second WebSocket to the same port, path `/stream`** | Same `adb reverse` (USB) and same TLS + pinned key (Wi-Fi); no new firewall rule; the control session stays light | A ticket to tie it to the session |
| C. Raw TCP on another port | Least overhead | Another `adb reverse`, another TLS setup, another Windows firewall prompt |

**B.** The tablet opens it only when the PC offers a stream, with a
**one-time ticket** (32 random bytes, valid 10 s, bound to the session
and its device) received on the authenticated session. The server routes
by path in the handshake callback it already has (`accept_hdr_async`,
Origin check unchanged). Nothing in the frozen core changes: the stream
connection never sends `hello`.

### USB: check the process on the other end

USB sessions are trusted without PIN because the cable is the proof. But
`hello` only *declares* who is connecting, so a confirmation "per
device" proves nothing: any local process can reach `127.0.0.1:47321`
and claim to be the tablet. A real USB connection, though, always comes
from **the adb server**: `adb reverse` makes the adb server open the
connection on the PC side. So the desktop checks, when it accepts a
connection on the USB port, which process owns the other end:

- **Linux**: the accepted socket's peer address (`127.0.0.1:<port>`) is
  looked up in `/proc/net/tcp` (and `tcp6`): the row whose local address
  is that peer and whose remote port is ours gives the socket's inode and
  uid. The process owning that inode (`/proc/<pid>/fd/* →
  socket:[inode]`) must be the process listening on the adb server port
  (5037, or `ANDROID_ADB_SERVER_PORT`, the same lookup with state
  `LISTEN`). A server run by another account (root through `sudo adb
  start-server`) hides its descriptors: then the peer socket's uid must
  be the listener's uid. Checked on this PC on 2026-11-27: the tablet's
  session socket belongs to `/usr/lib/android-sdk/platform-tools/adb`,
  uid 1000, the process listening on 5037.
- **Windows**: `GetExtendedTcpTable` with `TCP_TABLE_OWNER_PID_CONNECTIONS`
  gives the owning PID of the client side of the connection (no
  administrator rights needed, like `netstat -ano`); it must be the PID
  listening on 5037 (`server_owner.rs` already finds it).
- The check runs **once per connection**, at accept, before `hello` is
  read; a refusal closes the connection and is logged with the peer's
  program (when known) and shown in the USB card ("une connexion USB
  refusée : elle ne venait pas d'adb").

**Applied to the whole USB port, keys included** (recommended): another
account sending keys into the session is as serious as reading the
screen, and the check costs nothing for a real tablet. What it changes:

| Who connects to the USB port | Today | With the check |
|---|---|---|
| The tablet through `adb reverse` | Accepted | Accepted |
| A program of another account | Accepted | **Refused** |
| A sandboxed app of the same account (snap, Flatpak with network) | Accepted | **Refused** |
| `fake-tablet`, e2e tests, `server.rs` tests | Accepted | Accepted in **test mode** only (`PADBOARD_TEST_DIR`) and in unit tests (the check is a `PeerPolicy` in `ServerContext`: `AdbServer` normally, `Any` there) |
| An emulator on another adb server (`ANDROID_ADB_SERVER_PORT=5039`, our dev setup) | Accepted | Refused unless Padboard uses that server too: the check follows `ANDROID_ADB_SERVER_PORT` like adb does |

What it does **not** stop, written in SECURITY.md: the adb server itself
accepts commands from any local account on port 5037 (adb's own model),
so another account can still run `adb shell` on the tablet and open a
connection from the tablet's side, which then arrives through the adb
server. The check removes the direct path (connect to a port); it does
not make a shared PC safe against its other accounts. An app on the
tablet reaching the tablet's `127.0.0.1:47321` also arrives through adb:
the tablet is a dedicated device, kiosk mode allows no other app.

### Starting a stream: confirmation and indicator

- **Confirmation on the PC the first time** a device starts a second
  screen: a dialog in Padboard's window (brought to the front) naming the
  device and the transport, "Autoriser" / "Refuser". It is **remembered
  only when the connection is verified**: a Wi-Fi session (paired, TLS,
  pinned key, token) or a USB session that passed the peer check. In test
  mode the peer check is off, so nothing is remembered there.
  **Built** (`screen/consent.rs`, 2026-11-28): asked in
  `server::confirm_second_screen` after the capability check (a tablet
  that cannot show it is never asked about) and before the source
  starts; the question is `Snapshot.screen_request` (window shown,
  `ScreenRequestDialog`, refuse focused, Escape refuses), answered with
  `answer_screen_request`; 60 s without an answer = refused (the tablet
  gets *refused on the PC*). Remembered in `screen-devices.json`
  (owner-only) by device id, shown in *Second écran autorisé*
  (`forget_screen_device`), forgotten with the pairing (`revoke_device`).
  A device allowed earlier but connected unverified is asked again.
  GNOME on Wayland never lets an app bring its window to the front
  (focus stealing prevention): the dialog alone went unseen on the PC
  (2026-11-28). So the question is also a **critical desktop
  notification** (`screen/notice.rs`, `org.freedesktop.Notifications`)
  with *Autoriser* / *Refuser* buttons, a click opening the window, closed
  once answered; the window also asks for attention (Windows: the taskbar
  flashes; the Windows behaviour is in the Windows test plan). Checked on
  the PC with the SM-T580: answered from the notification.
- **Always visible while it runs**: the tray icon changes (a variant of
  the Padboard icon with a dot, generated by `icons.mjs`) and its tooltip
  says "Second écran : <device>"; the tray menu gains **"Arrêter le second
  écran"**; the window's header shows the same with an "Arrêter" button.
  On GNOME the portal adds its own screen sharing indicator; on Windows
  ours is the only one, so it is never hidden.

### Frames and flow control

- PC → tablet, binary messages: `u8 kind` (frame), `u64` capture time
  (µs, PC monotonic clock), `u8 flags` (key frame), then the access unit
  (H.264 Annex B, SPS/PPS repeated before key frames).
- Tablet → PC, small binary messages: **ack** (capture time, decode µs)
  when a frame is released to the display, as in the prototype; **input**
  (section 6); **keyframe request** after a decoder error.
- The PC allows **at most 2 frames sent and not yet acknowledged**. Above
  that, captured frames are dropped *before* the encoder (never an
  encoded P-frame, which would break the picture), so a slow link lowers
  the frame rate instead of piling up latency. Over Wi-Fi the bitrate
  starts at 8 Mbit/s and steps down (8 → 5 → 3 Mbit/s) when frames are
  dropped for more than a second, and back up slowly (`screen/bitrate.rs`,
  pure, unit-tested). How it works:
  - **Missed frames**, counted by the stream loop: while the window is
    full, each whole frame time is one picture the tablet could not take
    (a shorter wait misses nothing). An estimate: it assumes the screen
    keeps changing, which is when the window stays full.
  - **Down**: two lossy seconds in a row (a tenth of the frames missed
    or more), then 2 s to settle (the encoder takes the new rate, frames
    in flight drain) before judging again; never below 3 Mbit/s, where
    the flow control lowers the frame rate as on USB.
  - **Up**: one step after 10 clean seconds, never above 8. A step up
    followed by a step down within 10 s doubles that wait (20, 40, up
    to 80 s); a step up that holds 10 s brings it back to 10 s.
  - **Applied** while running: `FrameSource::set_bitrate`; GStreamer's
    `vah264enc` `bitrate` (kbit/s) and `vp8enc` `target-bitrate` (bit/s),
    Media Foundation's `CODECAPI_AVEncCommonMeanBitRate` on either
    encoder. USB stays at 12 Mbit/s, never changed. Logged at INFO
    (*Wi-Fi bitrate*, *Wi-Fi bitrate changed* with the missed frames).
  - Not tried on a real Wi-Fi link yet (0.5 point 4).
- `TCP_NODELAY` on both ends (OkHttp sets it; tungstenite: on the socket).

### Targets

| | USB (`adb reverse`) | Wi-Fi (TLS) |
|---|---|---|
| Bitrate | 12 Mbit/s (40 passed without loss in the prototype) | 8 Mbit/s, adaptive down to 3 |
| Frame rate | 60 | 60, lower under load |
| Latency, capture → shown (p50) | ≤ 30 ms (prototype: 23.6 ms) | ≤ 50 ms |
| Glass to glass (estimate) | ~40–55 ms | ~60–80 ms |

Wi-Fi was not measured yet; the reachability limits of
`install-tablet.md` (client isolation, meshes) apply even more here.

## 5. Tablet

- **Decoding**: `MediaCodec` onto a `SurfaceView` (hardware composition,
  no Compose drawing per frame). SM-T580: `OMX.Exynos.avc.dec` (level
  4.2, **max 1920×1088**: no native 1920×1200; the software decoder
  manages ~15 fps) and `OMX.Exynos.vp8.dec`; `KEY_LOW_LATENCY` refused
  (-1010): configured without it after a refusal (prototype). The tablet
  sends its decoders' limits (`MediaCodecInfo`) in the capability, the
  PC picks the size (1728×1080 for the SM-T580).
- **The second screen**: a full-screen `SecondScreen` composable hosting
  the `SurfaceView` (`AndroidView`), black bars when the picture is not
  16:10, screen kept on, screensaver off while it runs. While it starts:
  "Connexion au PC…"; if the stream stops (PC stopped, link lost): back
  to the grid, with the usual disconnected card if the session is gone.
- **Leaving it** (decided, section 10):
  - **a long press on a volume key** (either): the activity receives the
    key events even in lock task mode; the second screen tracks the
    press (`KeyEvent.startTracking`, `onKeyLongPress`) and consumes both
    volume keys while it runs (no system volume panel over the picture);
  - **"Arrêter le second écran" on the PC** (tray menu, window);
  - maybe a **tab at the top centre**, faded (alpha only), that reacts
    only to a press held 1 s, never to a tap, so a click near the top of
    the PC's screen is not taken. Tried on the tablet before it is kept.
  - Not the top-right corner: on Windows it is the close button of
    maximised windows.
- **Built** (2026-11-28, `screen/` and `ui/screen/` in the app):
  `ScreenDecoders` (hardware decoders from `MediaCodecList`, the real
  screen size) in `hello`; `ConnectionManager.screen` holds the offer,
  which opens `/stream` on the session's own client (Wi-Fi: pinned like
  the session; right after pairing, pinned to the key just accepted);
  `ScreenPlayer` feeds `MediaCodec` on one thread, shows and acks on
  another, asks for a key frame until one arrives, and never ends the
  app (a decoder failure becomes `decoder_failed`). `SecondScreen` draws
  over everything but an update, pauses the screensaver (it dims the
  window) and shows the way out for 4 s. Volume keys: `VolumeExit`
  (JVM-tested), from `MainActivity.onKeyDown/onKeyUp`: the first repeat
  (Android's long press) leaves. Measured in the real app on the
  SM-T580, H.264 test pattern: **57–58 fps**, acks p50 15–20 ms (49 fps
  before the encoder fix); VP8 (`PADBOARD_SCREEN_ENCODERS=vp8`,
  `OMX.Exynos.vp8.dec`): **58–60 fps**, acks p50 19–20 ms.
  `KioskCornerTest` draws it too (API 37 emulator with
  `PADBOARD_TEST_GPU=swiftshader_indirect`: its SurfaceView aborts the
  guest GPU).
- **Kiosk corner**: in kiosk mode the bottom-left 40 dp stay free as on
  every screen. The picture is still drawn there, but touches that
  **start** in the corner are not sent to the PC, so the 5 s exit gesture
  works and never holds the mouse down on the PC. That area of the PC's
  picture (about 54×54 pixels of the 1728×1080 picture, 60×60 on a
  1920×1080 monitor: Windows 10's Start button,
  the left end of a bottom taskbar) cannot be touched; documented in
  `install-tablet.md` (use a grid button for the Windows key instead).
  `KioskCornerTest` covers the new screen.
- **Memory**: decoder buffers ~6 × 2.8 MB. Dropping the grid's cached
  page layers while the stream runs would save most of the ~65 MB they
  take, but the first composition of the grid costs ≈ 1.3 s of main
  thread on the SM-T580 (CLAUDE.md, tablet startup). **Measured before
  deciding**: the return to the grid with and without the layers
  (release build, `dumpsys gfxinfo` framestats, frame times of the first
  second). The layers are kept if dropping them makes the return
  stutter; memory is then checked with the stream running (`dumpsys
  meminfo`, no low-memory kill of the app).

## 6. Touch as mouse (step 3)

Absolute positions (the cursor goes where the finger is), normalised to
the picture (0–1), so the PC maps them to the right monitor:

| Touch | Mouse |
|---|---|
| Tap | Left click |
| Hold still 500 ms | Right click |
| Drag | Left button down, move, up |
| Two-finger drag | Scroll (wheel / smooth scroll) |
| Pinch | Nothing in 0.5 |

- **Windows**: `SendInput` with `MOUSEEVENTF_ABSOLUTE |
  MOUSEEVENTF_VIRTUALDESK`, coordinates mapped to the captured monitor's
  rectangle in the virtual desktop. Touch injection
  (`InjectSyntheticPointerInput`, Windows 10 1809+) is a later option.
  Elevated windows ignore it (known limit, already documented for keys).
- **Linux**: the **RemoteDesktop portal**, in the same session as
  ScreenCast (one consent dialog), the pointer driven through **EIS**
  (`ConnectToEIS`, libei protocol with the `reis` crate, MIT, pure Rust).
  `uinput` cannot aim at one monitor on Wayland, so it is not used here.
  The portal's own `NotifyPointerMotionAbsolute` was tried first and
  **refused every position** on a virtual monitor (GNOME 50,
  xdg-desktop-portal 1.21.1: it checks positions against the stream's
  `size`, which a virtual stream does not have in `Start`'s results; only
  `id`, `source_type`, `mapping_id`): "Invalid position". Relative moves
  passed. EIS gives the absolute pointer one region per stream, matched
  by `mapping_id` (`screen/eis.rs`). Known upstream:
  [flatpak/xdg-desktop-portal#2077](https://github.com/flatpak/xdg-desktop-portal/issues/2077)
  (same versions, the frontend's `check_position()` rejects a virtual
  stream's unknown `(0, 0)` size), fixed by
  [#2078](https://github.com/flatpak/xdg-desktop-portal/pull/2078) (open
  on 2026-11-28); EIS stays, it works on both.
- Input travels on the stream connection: it ends with the stream.

**Built** (2026-11-28): the tablet reports touches (`StreamFrame` 04:
action, finger, position 0–65535 on the picture, age µs; never a finger
that went down in the kiosk exit corner, `TouchFrames`); the PC
recognises the gestures (`screen/touch.rs`, pure, unit-tested) and
injects them. Checked with the SM-T580 on GNOME 50 (`adb shell input`):
tap = click, hold = the desktop's context menu under the finger, drag =
rubber band, all through one GNOME question (picture and pointer).

**Latency** (touch → pointer moved on the PC), measured: the tablet
takes **9–13 ms p50** from the touch to its message (`MotionEvent` time
to send; Android delivers input once per frame), USB adds about a
millisecond, the PC sends the input to EIS in **0.04 ms p50**, then the
compositor moves the pointer at its next frame (≤ 16 ms at 60 Hz): about
**20 ms** to the PC's screen; seeing it on the tablet adds the stream's
~20 ms (capture to display). With real fingers (Hugo, a Files window
moved to the virtual monitor): tap, hold, drag and two-finger scroll all
work; tablet 8–9 ms p50 (10–14 ms p90), EIS 0.01–0.05 ms, nothing
dropped.

## 7. Windows extended screen (step 4): Virtual Display Driver

Decided by Hugo (#20, 2026-11-27; `CLAUDE.md`, exceptions): downloaded on
demand, never bundled. **No VDD code before the checks below, made by
Hugo on Windows.**

- **Download**: the official signed release of
  `VirtualDrivers/Virtual-Display-Driver` on GitHub, version and SHA-256
  pinned in the code (bumped by a script, like
  `platform-tools-pin.sh`); each `.dll`, `.cat`, `.sys` checked for a
  valid Authenticode signature by the SignPath Foundation (signer **and**
  issuer). The latest release (25.7.23, 2025-07-23) ships
  `VirtualDisplayDriver-x86.Driver.Only.zip`: despite its name, the x64
  driver **24.12.24** (`DriverVer 11.30.4.434`), the same files as
  25.5.2's `Signed-Driver-v24.12.24-x64.zip`; signer SignPath
  Foundation, issuer GlobalSign GCC R45 CodeSigning CA 2020 (checked by
  Hugo, Windows test plan section 21). It installs with Secure Boot on;
  Bitdefender said nothing.
- **Dialog first**: what it is (a virtual monitor driver, a separate
  project), MIT and MS-PL, not made by Padboard, an administrator prompt
  follows, how to remove it.
- **Install**: Padboard starts itself elevated once (`runas`,
  `padboard-desktop.exe --install-display-driver <dir>`): `pnputil
  /add-driver MttVDD.inf /install` and a root-enumerated device created
  with SetupAPI (`SetupDiCreateDeviceInfo` + `DIF_REGISTERDEVICE` +
  `UpdateDriverForPlugAndPlayDevices`). Removal from Padboard: device
  removed, `pnputil /delete-driver`.
- **Mode list** written to `vdd_settings.xml` at install (1728×1080 @
  60 first): the published driver starts at **800×600** and 1728×1080 is
  not in its default list (section 21).

### Turning the monitor on and off

The virtual monitor should exist only while the second screen runs
(Windows moves windows onto it otherwise).

**VDD's control pipe** (read in `MttVDD/Driver.cpp`, master, 2026-11-27):

- `\\.\pipe\MTTVirtualDisplayPipe`, message mode, created by the driver
  (in its WUDF host) with the security descriptor `D:(A;;GA;;;WD)`:
  **Everyone, full access**, no integrity label beyond the default
  (medium): any process of any account at medium integrity can use it,
  **no administrator rights**.
- Commands (UTF-16 text, one per connection, 127 characters max):
  `PING` (answers `PONG`), `SETDISPLAYCOUNT <n>` (writes the count to
  `vdd_settings.xml`, then `RELOAD_DRIVER`), `RELOAD_DRIVER`
  (re-initialises the adapter), `GETSETTINGS`, `SETGPU "<name>"`,
  `GETALLGPUS`, `GETASSIGNEDGPU`, `D3DDEVICEGPU`, `IDDCXVERSION`, and
  toggles (`LOGGING`, `LOG_DEBUG`, `HDRPLUS`, `SDR10`, `CUSTOMEDID`,
  `PREVENTSPOOF`, `CEAOVERRIDE`, `HARDWARECURSOR` with `true`/`false`).
- Settings live in `C:\VirtualDisplayDriver\vdd_settings.xml` (path
  from the registry), written by the driver itself.

**Checked on Windows** (2026-11-28, Windows test plan section 21, the
published driver 24.12.24): the pipe opens without administrator
rights (Everyone, full access, as read), but it is in **byte mode** and
**`PING` gets no answer**, nor `IDDCXVERSION`, `GETSETTINGS`,
`GETALLGPUS`, `GETASSIGNEDGPU`: the `master` source read above is newer
than the published driver. `SETDISPLAYCOUNT 0` writes the count and
reloads, but the monitor **comes back** 0.6 s later; `RELOAD_DRIVER`
unplugs and plugs it back (≈ 2 s). **The pipe cannot turn the monitor
off.** The questions it was meant to answer:

1. Does `SETDISPLAYCOUNT 0` work (the adapter is initialised with
   `MaxMonitorsSupported = numVirtualDisplays`: 0 may fail), and does a
   reload really unplug the existing monitor (no `IddCxMonitorDeparture`
   seen in the reload path) and plug it back with `SETDISPLAYCOUNT 1`?
2. How long a reload takes, and whether windows come back to the main
   monitor.
3. The pipe's real ACL (`accesschk` or PowerShell `[System.IO.Directory]::GetAccessControl`
   on the pipe) and whether a standard user can use it.
4. Windows 10 and 11, Secure Boot on; Bitdefender's reaction to the
   driver install and to the pipe use.

**Security note** (for the dialog and SECURITY.md): the pipe is VDD's,
present whenever it is installed. Any local account can change its
settings or reload it; a malformed `SETGPU` (no quotes) reads past the
string it builds and may crash the driver host. That is a property of
VDD, said in the dialog ("a separate project with its own control
channel"), and a reason to offer its removal from Padboard.

**Instead: detach and attach the monitor with `SetDisplayConfig`
(CCD)**, to evaluate. Hugo saw (section 21) that *Settings → Display →
Disconnect this display* on the virtual monitor detaches it from the
desktop **without administrator rights and without reloading the
driver**: the adapter stays installed, the monitor present for Windows,
its windows go back to the other monitors; *Connect* brings it back at
once, the same `DISPLAYn`, at the same place. Settings does that with
the Connecting and Configuring Displays API, which a standard user may
call; so can Padboard:

- **Install once** (administrator, the dialog above): driver, device,
  `vdd_settings.xml` with 1728×1080 @ 60. Then the monitor is
  **detached** at once, and kept detached outside sharing.
- **Find it**: `QueryDisplayConfig(QDC_ALL_PATHS)`, then for each path
  `DisplayConfigGetDeviceInfo(DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME)`:
  VDD's target is the monitor named *VDD by MTT*
  (`monitorFriendlyDeviceName`, as Hugo saw it; its `monitorDevicePath`
  to be noted in the check below), never found by its `DISPLAYn` (it
  changes on a reload).
- **Attach** when the second screen starts: that path marked
  `DISPLAYCONFIG_PATH_ACTIVE` with a source mode of 1728×1080 placed
  right of the main monitor (top aligned), the others unchanged;
  `SetDisplayConfig(SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG |
  SDC_ALLOW_CHANGES | SDC_SAVE_TO_DATABASE)`; then Desktop Duplication
  of that output. **Detach** when it stops: the path inactive, applied
  the same way.
- **Left attached** (Padboard killed, crash): detached at Padboard's
  launch and when sharing stops; a launch never attaches it.
- **To check on Windows** (a section of the test plan, before any
  code): from a normal (not elevated) process, attach and detach by
  CCD; how long each takes; where windows go; that the position and
  1728×1080 hold across attach / detach and a reboot; what Windows
  does with a topology saved while it was attached (`SDC_SAVE_TO_DATABASE`
  or not); Windows 10 and 11; Bitdefender.
- **Fallback** if CCD cannot do it: an administrator prompt at each
  start (disable / enable the device through an elevated Padboard),
  rather than a monitor attached for good. **Never a scheduled task
  running elevated** to avoid the prompt: Bitdefender ATC flags that
  pattern.

### Plan for 0.5.0-rc.2 (approved 2026-11-30)

Hugo's decision of 2026-11-30, made concrete, approved with the
decisions at the end of this section. Step 0 is a check on Windows
(`scripts/windows/vdd-ccd-probe.ps1`, Windows test plan section 25):
no other VDD code before its result.

**0. Check CCD on Windows first** (Windows test plan, a new section;
~15 min). The only proof so far is Settings' *Disconnect this display*.
A PowerShell script (`scripts/windows/vdd-ccd-probe.ps1`, C# through
`Add-Type`, run **not elevated**) lists the paths with their target
names, then detaches and attaches *VDD by MTT* with `SetDisplayConfig`.
It writes down:
- the return codes;
- the time each call takes;
- where the windows go;
- the `monitorDevicePath`;
- whether 1728×1080 and the position hold, and after a reboot;
- whether an attach applied without `SDC_SAVE_TO_DATABASE` survives a
  hot-plug, a lock or a reboot.

If a standard user cannot do it (decided): an administrator prompt at
each start of the extended screen, explained the first time; the mirror
stays available without any prompt.

**Step 0 result (2026-11-30, Windows test plan 25.1): a standard user
can.** Not elevated, every `SetDisplayConfig` returned 0. Detach
71–101 ms, attach 61–90 ms, no flicker, the main monitor untouched.
What it changes for the steps below:
- **Finding VDD**: by its target name `VDD by MTT` or device path
  `\\?\DISPLAY#MTT1337#…`. Adapter LUIDs change at every boot and GDI
  names move, so neither is ever kept.
- **The mode is always Padboard's**: Windows' own topology (at install,
  and through Win+P *Étendre*) attached VDD in 800×600 @ 30 Hz.
  Padboard always supplies the 1728×1080 source mode itself. Writing
  only 1728×1080 in `vdd_settings.xml` (step 3) also keeps Win+P from
  picking another one.
- **Windows go back by themselves**: with *Mémoriser les emplacements
  des fenêtres* on (a Windows setting, on by default on many PCs),
  windows that were on the virtual monitor go back onto it at the next
  attach, and not always (they stayed on the main monitor during a 2 s
  cycle). Padboard never changes that setting. install-windows.md says
  so: a window may reopen on the tablet's screen, and it comes back when
  the screen stops.
- **Saved or not** (choice for Hugo, below). Measured:
  - *Not saved*: a reboot while attached comes back **detached** (good),
    but Win+P does not see the attach. The panel shows *Écran du PC
    uniquement* already selected and choosing it does nothing. The
    rescue then takes **two steps** (*Étendre*, which re-attaches it at
    800×600 @ 30, then *Écran du PC uniquement*).
  - *Saved* (`SDC_SAVE_TO_DATABASE` on attach and on detach): Win+P
    shows *Étendre* and one *Écran du PC uniquement* detaches it.
    Not measured: a reboot with a saved attach (expected to come back
    attached, until Padboard's launch detaches it, item 4.3).
  - **Decided (Hugo, 2026-11-30)**: save both the attach and the
    detach. The rescue works in one step, and Padboard's launch
    detaches a monitor left attached. The cost: after a crash and a
    reboot, the monitor stays attached until Padboard starts (it starts
    with the session when autostart is on). Not saving instead means a
    two-step rescue, which users will get wrong.
  - **Rescue for the docs** (install-windows.md and the dialog), with
    the saved choice: *if the tablet's screen stays on the PC after
    Padboard closed: press Win+P, then choose « Écran du PC
    uniquement »*. Without saving, it would be: *Win+P → « Étendre »,
    then Win+P → « Écran du PC uniquement »*.
- **Open question, to check in rc.2** (Hugo's PC, without remote
  access, with the LG at a high refresh rate): attaching and detaching
  must **never change the mode (resolution, refresh rate) of a physical
  monitor**. Padboard passes their paths and modes back unchanged, but
  `SDC_ALLOW_CHANGES` lets Windows adjust them. In step 0 the LG ended
  at 60 Hz where WMI read 179 at the start, most likely because the
  remote access reimposes 60 Hz when it reconnects after a reboot; not
  proven either way. If it does change, drop `SDC_ALLOW_CHANGES` or
  read the modes back and restore them.
- Not done in step 0: a physical monitor switched off and on while
  attached (it would have cut the remote access), Windows 10.

**1. Download and checks** (`screen/windows/vdd/`, like `platform_tools/`):
- Pinned: release `25.7.23`, asset `VirtualDisplayDriver-x86.Driver.Only.zip`
  (x64 driver 24.12.24), its size and SHA-256. `scripts/vdd-pin.sh`
  reads the GitHub release, prints the new values and `--check`s the
  pin. A weekly CI check, as for Platform-Tools.
- Saved to `%LOCALAPPDATA%\io.github.hugoambiehl.padboard\vdd\<version>\`
  and extracted with the same zip checks as adb (paths, sizes).
- Authenticode on every `.dll`, `.cat` and `.sys`. The signer must be
  `SignPath Foundation` **and** the issuer `GlobalSign GCC R45
  CodeSigning CA 2020`. `authenticode.rs` gains the issuer, which also
  serves the planned update installer check. The `.inf` is covered by
  the `.cat`, which pnputil checks.
- Not x64 (ARM64 Windows): offered nowhere, said why.

**2. Dialog first** (fr / en, before any download):
- **What it is**: a virtual monitor driver from a separate project
  (`VirtualDrivers/Virtual-Display-Driver`), MIT and MS-PL, not made by
  Padboard, signed by the SignPath Foundation. The ancestor's license
  question is not raised (Hugo's decision).
- **What it changes**: a driver, a device, `C:\VirtualDisplayDriver`.
  It also brings its own control channel, open to any local account
  (security note above).
- **What comes next**: one administrator prompt. At rest the screen is
  detached; it is attached only while the tablet shows it.
- **How to remove it**: *Retirer l'écran virtuel*.
- **Without it**: the mirror stays available.

Buttons *Installer* / *Annuler*, with links to the project and its
licenses.

**3. One elevated install, no task, no service.** Padboard starts its
own executable elevated (`ShellExecuteExW` `runas`,
`padboard-desktop.exe --install-display-driver`), with no path from the
command line. That process:
- copies the checked zip into `%ProgramData%\Padboard\vdd\`, which only
  administrators may write, and checks it **again** there (SHA-256 and
  Authenticode): files in the user's folder could be swapped between
  the check and the install;
- writes `C:\VirtualDisplayDriver\vdd_settings.xml` (one monitor,
  1728×1080 @ 60 only, from a pure tested function) **before** the
  device exists, so the driver never starts at 800×600;
- runs `pnputil /add-driver MttVDD.inf /install`;
- creates the root-enumerated device (SetupAPI, hardware ID from the
  `.inf`);
- **detaches** the monitor at once, saved to the database;
- answers through its exit code and a small JSON file, which the normal
  Padboard reads and logs.

Refused UAC = nothing installed, said plainly. Already installed (by
Padboard or by someone else): used as is, after checking its version.

**4. Attach and detach** (`vdd/display.rs`, CCD, no administrator rights):
- **Finding it**: `QueryDisplayConfig(QDC_ALL_PATHS)`, the target whose
  device path or name is VDD's (from step 0); never a `DISPLAYn`, never
  another virtual display (Parsec).
- **Computing the change**: a **pure function**, tested from recorded
  path / mode arrays, turns *paths + main monitor + left/right* into the
  new configuration. The monitor becomes active at 1728×1080, placed
  against the main one and top-aligned; the other paths are untouched.
- **Attach**: when the second screen starts, before the capture.
  **Detach**: when it stops (the source's `Drop`).
- **Saved**: every attach and detach with `SDC_SAVE_TO_DATABASE`, so
  Win+P sees the real state and its rescue takes one step.
- **Physical monitors untouched**: their paths and modes are passed
  back as they are. After each change Padboard reads the active
  configuration again; a physical monitor whose resolution, position
  or refresh rate moved is put back (the previous configuration applied
  again), the attach counted as failed (mirror) and logged at WARN.
  `SDC_ALLOW_CHANGES` is tried only when the exact configuration is
  refused, and the same check follows.
- **Never left attached**:
  1. The source's `Drop`, and a panic hook.
  2. Ctrl+C, the end of the Windows session and every clean exit (the
     shutdown path that already saves pending edits).
  3. Every launch of Padboard detaches it if it is found attached.
     That is logged as a recovery.
  4. Padboard killed (Task Manager) or crashed hard: until the next
     launch, **Win+P → *Écran du PC uniquement*** detaches it at once,
     documented in install-windows.md and in the dialog. *Revised
     after the Windows test (test plan 26.1)*: that Win+P choice turns
     **every** other monitor off, so the documented rescue is now to
     start Padboard again (step 3), else *Settings → Display →
     Disconnect this display* (one step, other monitors untouched);
     Win+P only on a PC with one monitor. No guard
     process in rc.2 (decided: an extra process watching another one
     risks Bitdefender ATC for a rare case); reconsidered if the tests
     show it is needed.

**5. Capture and touch on that monitor.** Desktop Duplication of the
DXGI output whose `DeviceName` matches the CCD source's GDI name (not
the main monitor), read again from VDD's device path at every attempt
and every second: the GDI name moves (Windows test plan 28.4), and VDD
copying a physical monitor (« Dupliquer ») is treated as gone. It is already 1728×1080, so there are no bars. Touch
maps to that monitor's rectangle on the virtual desktop (the existing
`Geometry`). The pointer shape drawing (d330b66) matters here if VDD's
`HARDWARECURSOR` keeps the pointer out of the picture.

**6. UI** (the connections view's *Second écran* card, Windows):
- the state: not installed / installed / shown on the tablet;
- *Installer l'écran virtuel*;
- placement *À gauche* / *À droite* (default right; kept in
  `preferences.json`, read at each attach);
- *Retirer l'écran virtuel*.

The library entry says *écran étendu* once the driver is installed,
*miroir* before. Types mirrored by hand as usual, texts in both
languages.

**7. Removal**: *Retirer l'écran virtuel* (one administrator prompt,
`padboard-desktop.exe --remove-display-driver`).
It removes the device, runs `pnputil /delete-driver <oem>.inf
/uninstall`, and deletes `C:\VirtualDisplayDriver` and
`%ProgramData%\Padboard\vdd`. The downloaded copy goes too. The
*Licences* dialog lists Virtual Display Driver (MIT, MS-PL) as
*downloaded on request*, as for Platform-Tools.

**8. Fallback to the mirror**, logged and said once in the card. It
applies when:
- the driver is not installed or was refused;
- the device is gone (removed by hand);
- the attach fails;
- the monitor is not found within 3 s of the attach.

The stream then starts on the main monitor as today. It never blocks
the second screen.

**9. Parsec** (and other virtual displays): VDD is recognised by its own
target only. Parsec's monitors are never attached, detached or captured,
and a topology change keeps them as they are. Checked on Windows with
Parsec installed and its virtual display on, if Hugo has it.

**10. Tests**:
- **Rust, everywhere**:
  - the settings XML;
  - the configuration change (left / right, other monitors untouched,
    Parsec present, VDD missing);
  - recovery decided at launch;
  - the dialog's texts in both locales.
- **Windows CI**:
  - the Authenticode check of the real pinned zip (download in CI), the
    issuer included;
  - `QueryDisplayConfig` on the runner (no VDD: none found, nothing
    changed).

  No driver install in CI.
- **Windows test plan** (new section):
  - install with UAC, and UAC refused;
  - attach / detach timings and window moves;
  - left and right; touch on the extended screen;
  - Padboard killed with the screen attached (Win+P, then the next
    launch detaches it); the uninstaller's checkbox, and an update
    that never shows it;
  - a reboot while attached;
  - removal;
  - Parsec;
  - Bitdefender;
  - Windows 10 if available.

**Uninstalling Padboard** (decided): the uninstaller shows a checkbox
*Retirer aussi l'écran virtuel*, checked by default, only when the
driver is installed and **never during an update** (`/UPDATE`: neither
shown nor applied). Checked, it runs Padboard's own removal (the
elevated `padboard-desktop.exe --remove-display-driver`, the same code
as the button), before the files are deleted; marked `; Padboard:` in
`installer.nsi`. UAC refused: a message says how to remove it later
(reinstall Padboard and use the button, or Windows' device manager and
`pnputil`).

**Order of commits** (one branch, one PR): pin + download + checks →
settings XML + elevated install / removal → CCD (pure part, then the
calls) → guard and recovery → capture and touch on the output → UI and
dialog → docs (install-windows.md, SECURITY.md, Licences) → test plan
section.

**Decided by Hugo after step 0 (2026-11-30)**: VDD found by its target
name or device path only (never a `DISPLAYn`, never a LUID kept across
calls); the 1728×1080 mode always supplied by Padboard; attaches and
detaches saved to the database, so Win+P works in one step; the exact
rescue in the docs (*Win+P, then « Écran du PC uniquement »*); the
mode of physical monitors never changed. Code on its own branch
(`feat/vdd`, on top of #64), not merged before rc.1.

**Implemented on `feat/vdd` (2026-11-30)**, with these differences from
the steps above (all three approved by Hugo the same day):
- **Where**: `src/vdd/` (pure parts tested on Linux: pin, archive checks,
  settings XML, the CCD decisions), Windows calls in `vdd/windows/`
  (`ccd.rs`, `extended.rs`) and `vdd/elevated.rs`.
- **The elevated process downloads the pinned zip itself** and checks it
  again (SHA-256, then every signature), instead of copying the user's
  copy: nothing is taken from the user's folders, and an administrator
  answering the prompt for a standard user (another account, another
  `%LOCALAPPDATA%`) works the same. The user's process checks the same
  archive first, so a network or checksum problem is said before any
  prompt.
- **Device**: created with SetupAPI and the driver installed with
  `UpdateDriverForPlugAndPlayDevicesW` (as `devcon install`), not
  `pnputil` (this Windows' `pnputil` cannot create a root device).
  Removal: `DIF_REMOVE` on every `Root\MttVDD` device, then
  `SetupUninstallOEMInfW` on its `oemNN.inf` (from the device's
  `InfPath`, else found among `%windir%\INF\oem*.inf` by its catalog).
- **Recovery at launch** only for a monitor **Padboard** left attached
  (a `screen-attached` marker in the configuration folder, written
  before each attach, removed after each detach): a VDD installed and
  used by someone else is never detached at each launch.
- **Applying**: exactly as given first, `SDC_ALLOW_CHANGES` only if
  Windows refuses that; either way physical monitors are compared
  before and after, and put back (attach undone, mirror) if one moved.
- **Uninstaller's checkbox**: shown when Padboard's install marker
  (`%ProgramData%\Padboard\vdd\installed-by-padboard.json`) exists; a
  VDD installed by someone else is not offered for removal there.
- Windows test plan section 26 lists the checks.

**Decided by Hugo (2026-11-30)**: no guard process in rc.2 (Win+P
documented instead); the uninstaller's checkbox as above; an
administrator prompt at each start if step 0 fails; placement right by
default; SECURITY.md names VDD's control channel open to every local
account.

## 8. Protocol changes (`crates/protocol`)

- **Protocol 5 stays** (decided): `hello` gains an optional `screen`
  capability (frozen core: only an optional field): codecs, max
  width/height per codec, whether touch is sent. Tablets without it
  never see a second screen button work (the PC answers the press with a
  clear error on the tablet). A 0.4 tablet keeps working with a 0.5 PC.
- New messages on the session (names settled when coding, round-trip
  tests and fixtures as usual):
  - PC → tablet `screen:offer` { ticket, codec, width, height, fps };
  - tablet → PC `screen:stop` (volume key long press);
  - PC → tablet `screen:stopped` { reason } (PC stopped, capture lost,
    consent refused on Linux, refused on the PC…).
- The stream connection's binary format (section 4), versioned by a
  first byte, documented next to the types, with fixtures tested in Rust
  and Kotlin like the others.
- New action `SecondScreen` (`crates/actions` kinds, run by the desktop
  like navigation), in the library and the editor; generated types
  regenerated.

## 9. Licenses and downloads

| Component | License | How it arrives |
|---|---|---|
| Desktop Duplication, D3D11, Media Foundation | Windows APIs | Built into Windows |
| `windows` crate | MIT / Apache-2.0 | Already a dependency |
| Virtual Display Driver | MIT (+ MS-PL from Microsoft's sample) | **Downloaded on demand** (Windows, step 4), Authenticode-checked; listed in "Licences" as downloaded on request |
| xdg-desktop-portal, PipeWire | LGPL-2.1+ / MIT | The desktop's own |
| GStreamer core, base, good (VP8), bad (VA), pipewire plugin | LGPL-2.1+ | Distribution packages (`.deb` dependencies) |
| libvpx | BSD-3-Clause | Distribution package |
| `gstreamer-rs` bindings | MIT / Apache-2.0 | Crate (cargo-deny, cargo-about) |
| VA-API driver (Mesa, Intel media driver) | MIT | The system's |
| MediaCodec | Android platform (AOSP) | The tablet's |

Nothing paid, no account. x264 and openh264 are not used. Every new
crate is checked for MSRV 1.88 and the license allow-lists before it is
added (`gstreamer-rs`' MSRV to check: section 10).

## 10. Decisions and remaining questions

### Decided (Hugo, 2026-11-27)

1. **USB security**: a per-device confirmation alone is not enough (the
   identity in `hello` can be forged). The desktop checks that the peer
   of a USB connection is the adb server (section 4), on the whole USB
   port if it breaks nothing (recommendation: yes, with test mode
   exempt). On top: a confirmation on the PC the first time, remembered
   only for verified connections, and an always visible indicator (tray
   icon + "Arrêter") while the screen is shared. SECURITY.md says what
   remains (adb's own port).
2. **Protocol**: stays on 5, optional `screen` capability in `hello`.
3. **VDD on/off**: check its control pipe first (section 7: open to
   Everyone, `SETDISPLAYCOUNT`); no elevated scheduled task; failing
   the pipe, an administrator prompt at each start rather than a monitor
   plugged in for good. No VDD code before Hugo's checks on Windows.
   *Updated 2026-11-29*: the published driver's pipe answers nothing
   and `SETDISPLAYCOUNT 0` cannot turn the monitor off (section 7);
   Hugo asked to evaluate detaching it with `SetDisplayConfig` (CCD)
   instead, the administrator prompt staying the last resort.
4. **Leaving the second screen**: no top-right handle (Windows' close
   button). Long press on a volume key, stop from the PC, maybe a
   hold-only tab at the top centre, tried on the tablet.
5. **Construction order**: common plumbing first, tested with the test
   pattern and the Linux source on the development PC; Windows capture
   next. Delivery order unchanged.
6. **Grid layers**: measured before dropping them (section 5); kept if
   the return to the grid stutters.
7. **Kiosk corner**: the bottom-left area of the picture cannot be
   touched in kiosk mode; documented.
8. **Releases**: rc.1 = steps 1 to 3; VDD in a later 0.5 rc.

### Measured on the SM-T580 (2026-11-28)

Test pattern from the PC (GStreamer, 1728×1080), the decoder prototype
(branch `proto/screen`, throwaway) on the real protocol over USB:

| Codec | Frames/s | Bitrate | Decode (tablet) | Send → ack, p50 / p90 |
|---|---|---|---|---|
| H.264 (`vah264enc` → `OMX.Exynos.avc.dec`) | ~49 | 9.8 Mbit/s | 10.7 ms | 22.8 / 24.9 ms |
| VP8 (`vp8enc` → `OMX.Exynos.vp8.dec`) | ~59.6 | 8.9 Mbit/s | 12.2 ms | 19.5 / 21.6 ms |

- H.264 stayed under 60 fps: the source encoded one requested frame at
  a time (a valve opened for one frame, waited for the next picture, then
  for the VA encoder). **Fixed** (2026-11-28): two pictures are kept in
  the encoder (`ENCODER_AHEAD`), let in one by one by a probe holding
  credits (one back each time the stream takes a frame), besides the
  network's window of two unacknowledged frames. Measured on the PC with
  acks 20 ms after each send, as on the SM-T580 (ignored test
  `screen::gst::tests::throughput`): H.264 49.8 → 57.4 frames/s (the
  pattern pipeline alone gives ~57 here), VP8 60 → 60; encoded frames
  wait < 0.1 ms for the network (p90).
- `KEY_LOW_LATENCY` is refused by the Exynos decoder (as in step 1):
  configured without it.
- **Volume keys** (out of kiosk mode): a long press arrives as
  `onKeyLongPress` after ~250 ms; the key's repeats keep coming after
  the second screen closed, so every volume event is consumed until that
  key is released, otherwise the system's volume panel shows. Checked
  with a real key: no panel. To check again in kiosk mode (lock task).

### Measured on the PC: the real screen (2026-11-28)

GNOME 50 (Wayland), Ryzen AI 7 350 (Radeon 860M, Mesa VA-API), a virtual
monitor of 1728×1080 showing a 60 fps animation maximized, acks 20 ms
after each send (ignored test `screen::gst::tests::screen_cost`):

| Encoder | Frames/s (compositor → sent) | Padboard CPU | gnome-shell CPU |
|---|---|---|---|
| H.264 (`vapostproc ! vah264enc`) | 60 → 60 | 8 % of a core | 13 % |
| VP8 (`videoconvert ! vp8enc`, software) | 60 → 60 | 51 % of a core | 14 % |

PipeWire gives BGRA in system memory (no DMA-BUF asked yet);
`vapostproc` converts it on the GPU, VP8 needs `videoconvert` on the CPU
(part of its cost). A still screen costs nothing but the 2 repeats a
second.

### Remaining (2026-11-28)

1. **Windows, second run** (Windows test plan, section 22): the GPU
   path (video processor, hardware MFT on the monitor's card), the
   recovery after a lock or UAC, the logs of the `MF_E_BUFFERTOOSMALL`
   case if it comes back; some hardware MFTs refuse low latency or CBR
   (logged, kept); the real pointer shape instead of a dot.
2. **Linux encoders**: VA-API H.264 encode missing on some setups; VP8
   costs about half a core at 60 fps (measured). `VIRTUAL` source on
   GNOME and KDE 6 only.
3. **Latency over Wi-Fi** and with the TLS + WebSocket path on the
   SM-T580 (only USB measured so far).
4. **Decoder holding one frame**: a still screen's picture is sent again
   every 500 ms (Linux `keepalive-time`, Windows `STILL`); a faster
   single repeat after the last change, if the last change is seen late
   on the tablet.
5. **Kiosk mode**: the volume key long press and the kiosk corner on the
   second screen, with the 0.5 release candidate (Hugo; tablet test
   plan).
6. **Audio**: not in scope (the PC keeps its sound).
7. **Antivirus**: a program that captures the screen and injects input
   looks like remote-control software; VirusTotal checks of the rc
   builds, as usual.
8. **VDD** (section 7): the pipe checked (section 21: no answer, no
   off); next, detaching the monitor with `SetDisplayConfig` (CCD),
   checked on Windows before any code; then the extended screen.
9. **Portal bug** (absolute pointer refused on a virtual stream):
   [xdg-desktop-portal#2077](https://github.com/flatpak/xdg-desktop-portal/issues/2077),
   fix in [#2078](https://github.com/flatpak/xdg-desktop-portal/pull/2078);
   EIS meanwhile (our versions and the EIS workaround to add there as a
   comment).

Done since: gstreamer-rs 0.24 on Rust 1.88 and its `.deb` cost (0 MiB
added, plugins-extra only recommended); the H.264 ceiling (57–58 fps on
the tablet); the first-time confirmation on the PC; touch as mouse on
Linux; the volume key exit out of kiosk mode (real key).

## 11. Tests

- Rust: stream framing and flow control (drop before encode, ack window),
  ticket expiry and binding, the USB peer check (parsing of
  `/proc/net/tcp` rows and of the Windows table, from fixtures; the
  decision from peer, listener and uid), protocol fixtures (Rust +
  Kotlin), touch → mouse mapping (pure functions), pin script for VDD.
- Tablet: JVM tests of the stream client against a fake PC, androidTest
  of the second screen (corner free, leaving it with a volume key),
  measurements on the SM-T580 in release (latency acks, `dumpsys
  gfxinfo`, the return to the grid).
- Desktop e2e: the action in the editor; the stream in test mode with the
  test pattern source (no portal, no driver), the confirmation dialog and
  the "Arrêter" indicator.
- Manual: `windows-test-plan.md` (Duplication, MF encoder, the USB peer
  check with another program connecting, VDD install, pipe and removal,
  Bitdefender), `tablet-test-plan.md` (USB and Wi-Fi, volume key exit).
