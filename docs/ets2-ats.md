# Euro Truck Simulator 2 and American Truck Simulator

Padboard drives the truck through its own **game module**, built on SCS
Software's telemetry and input SDK (MIT): the buttons use the game's own
controls, so there is **no shortcut to set up**, and they light up with
the truck (indicators, lights, engine, parking brake, trailer…). Buttons
can also show the speed, the speed limit, the fuel and the navigation's
distance and time.

## Install the module

1. In Padboard, open the **Connections** view (button at the top right),
   card **Euro Truck Simulator 2 / American Truck Simulator**.
2. Games installed with Steam are listed. A game installed elsewhere:
   **Choose a game's folder…** and pick its folder (the one holding
   `bin`).
3. Click **Install the module** with the game closed. Padboard downloads
   the module of its own version from its GitHub release, checks it
   against the signed `SHA256SUMS`, and copies it to the game's
   `bin/win_x64/plugins` (Windows) or `bin/linux_x64/plugins` (Linux)
   folder. A development version of Padboard has no release: the module
   cannot be downloaded (see [development.md](development.md)).
4. Start the game. It asks to confirm that it uses the SDK's advanced
   features (window *CONFIRMATION*, one button): answer **OK** (it asks at
   each start). On Windows this window may open **behind the game's**,
   and the game waits for it: if loading seems stuck, press **Alt+Tab**,
   then **OK** (or **Enter**). It is the game's own window: Padboard cannot
   bring it forward. Padboard then connects by itself; the card says
   **Connected to …**.
5. Import the **Euro Truck Simulator 2 / American Truck Simulator** pack
   (profile menu → *Import a pack…*), or add the actions from the
   library's **Euro Truck Simulator 2 / ATS** group.

After a Padboard update the card offers **Update the module** (game
closed). **Remove the module** takes it out of the game's folder.

## Good to know

- The game must run the native version for your system: on Linux, the
  Linux build (not Proton).
- The buttons are dimmed while the game is not running; a press on a
  dimmed button sends nothing (as for OBS while it is closed).
- **The game obeys the buttons only while it is in front**, as with the
  keyboard: it ignores its controls, Padboard's included, while another
  window is in front, and a press made meanwhile is lost (not done later).
  The truck's states keep updating.
- **Headlights** turns the game's light switch (parking lights, low
  beams, off): the button is lit as soon as the parking lights or the low
  beams are on. **High beam** has its own button.
- Very old `controls.sii` files may lack some of the game's controls: if a
  button does nothing, reset the controls to their defaults in the game's
  options.
- The horn, the air horn and the light horn can be held (*Hold* in the
  button's gestures): the control stays down while you press.
- Speeds and distances follow the game: km/h, litres and km in ETS2; mph,
  gallons and miles in ATS. The speed is cut to whole units like the
  game's speedometer (10.9 km/h shows 10).
