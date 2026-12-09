# Packs

A pack is a Padboard profile or page as a file: the buttons for an
application or a game, ready to import. The packs in this folder ship
with Padboard: the editor offers them under *Importer un pack…* (profile
menu), offline. Any other pack is imported from a file.

| Pack | Kind | What it holds |
|---|---|---|
| `trucks` | profile | Euro Truck Simulator 2 / American Truck Simulator: the truck's controls and a dashboard through Padboard's game module (no shortcut), shown when the game is in front |
| `discord` | page | Discord's microphone and sound with their real state, through the Discord integration (no shortcut, #92), and the PC microphone |
| `f1` | page | F1 25's race read from the game's telemetry (#40): position, lap, fuel, DRS, flags, safety car / VSC; no shortcut (the game takes no commands) |
| `obs` | page | Record, stream, a scene, two audio inputs (OBS WebSocket) |
| `aeternum` | profile | Project Aeternum's 35 overlay shortcuts on four pages, on F13–F24 alone, with Ctrl and with Shift (to record once in Aeternum's General Settings) |

## Making one

0. Look for a direct integration first. Before a pack for a new
   application or game relies on keyboard shortcuts, check whether it
   can be driven or read directly within the project's rules (free and
   open source, no approval needed, one install only): a local API, a
   telemetry SDK, a documented protocol (like OBS WebSocket). Open an
   issue with what was found; shortcuts only when nothing fits, said in
   the pack's `setup` if its buttons cannot show a state (#92, #93).
1. Build the profile or the page in Padboard.
2. Export it: *Exporter le profil…* (profile menu) or *Exporter la
   page…* (page menu). Secret header values are never exported.
3. Add `description` (one sentence) and, if the application needs
   setting up first (key bindings…), `setup`: both are shown before
   import.
4. For this folder: one file per language, `<id>.en.json` and
   `<id>.fr.json`, with the same buttons (only the texts differ), then
   add the id to `BUILTIN` in `apps/desktop/src-tauri/src/packs.rs`.
   Hotkeys use the application's **default** bindings, or F13–F24 when
   the user binds them in the application.

Before importing, Padboard lists every command, HTTP address and
« Ouvrir » target of a pack; commands and programs started by « Ouvrir »
run only once approved on the PC ([SECURITY.md](../SECURITY.md)).
