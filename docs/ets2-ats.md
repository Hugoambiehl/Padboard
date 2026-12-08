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
4. Start the game. It says that it uses the SDK's advanced features: accept
   with **OK** (it asks at each start). Padboard connects by itself; the
   card says **Connected to …**.
5. Import the **Euro Truck Simulator 2 / American Truck Simulator** pack
   (profile menu → *Import a pack…*), or add the actions from the
   library's **Euro Truck Simulator 2 / ATS** group.

After a Padboard update the card offers **Update the module** (game
closed). **Remove the module** takes it out of the game's folder.

## Good to know

- The game must run the native version for your system: on Linux, the
  Linux build (not Proton).
- The buttons are dimmed while the game is not running.
- Very old `controls.sii` files may lack some of the game's controls: if a
  button does nothing, reset the controls to their defaults in the game's
  options.
- The horn, the air horn and the light horn can be held (*Hold* in the
  button's gestures): the control stays down while you press.
- Speeds and distances follow the game: km/h, litres and km in ETS2; mph,
  gallons and miles in ATS.
