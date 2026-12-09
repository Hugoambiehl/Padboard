# Discord

Padboard mutes your microphone and Discord's sound through Discord's
**local API** (the one Discord's own overlay and streaming tools use):
no keyboard shortcut to set up, and the buttons show the real state,
even when you click Discord's own buttons.

Discord only lets an application in **your name** do this. You create it
once (two minutes, free, no review by Discord: an application's owner
may use the voice permissions on their own account), give Padboard its
id and secret, and authorize it once.

## Set it up

1. In Padboard, open the **Connections** view, card **Discord**.
2. Click **Open the portal**: Discord's
   [developer portal](https://discord.com/developers/applications)
   opens in the browser (sign in with your Discord account). Click
   **New Application**, give it any name (*Padboard*), accept the terms.
3. In its **OAuth2** tab, **Add Redirect**: `http://localhost` (the
   card has a copy button), then **Save Changes**.
4. Still in **OAuth2**, copy the **Client ID** and the **Client
   Secret** (click **Reset Secret** if it is not shown) into the card,
   then **Save**. Padboard keeps the secret on this PC in `discord.json`,
   a file only your account can read, and never shows it again.
5. With Discord running, click **Authorize**: Discord asks whether
   *Padboard* (your application's name) may control your voice
   settings. Accept. Padboard keeps the authorization and renews it by
   itself: Discord does not ask again at the next start.
6. Import the **Discord** pack (profile menu → *Import a pack…*), or
   add the actions **Discord mic** and **Discord sound** from the
   library's **Discord** group.

## How the buttons behave

- **Discord mic** mutes or unmutes your microphone in Discord; it lights
  up while muted.
- **Discord sound** deafens or undeafens Discord; it lights up while
  deafened.
- As in Discord, the microphone is muted while the sound is: the mic
  button is lit then, and pressing it turns both back on (Discord itself
  refuses to unmute only the microphone while deafened).
- Padboard checks Discord's answer after each press: a change Discord
  did not make is reported as an error, never shown as done.
- While Discord is closed the buttons are greyed out; Padboard looks for
  it every 3 seconds and reconnects by itself when it starts again.
- The pack's **PC microphone** button mutes the system microphone, for
  every application (not Discord's setting).

## If it does not work

- **Discord refuses the secret**: copy it again (*Edit the
  application*); after **Reset Secret** the old one no longer works.
- **Timed out**: nobody answered Discord's window within 2 minutes;
  click **Authorize** again and accept in Discord.
- **Discord does not know this Client ID**: check the number (OAuth2 →
  Client ID).
- **The saved authorization is no longer valid**: you removed it in
  Discord (User Settings → Authorized Apps) or reset the secret; click
  **Authorize** again.
- **Linux**: Padboard finds Discord's socket in the usual places, the
  Snap (`snap.discord`) and Flatpak (`com.discordapp.Discord`) ones
  included.
- **Forget the application** removes the id, the secret and the
  authorization from Padboard. To revoke it on Discord's side too:
  Discord → User Settings → Authorized Apps; you may also delete the
  application in the developer portal.

Padboard talks only to the Discord app on this PC, and to
`discord.com` to turn the authorization into a token (and renew it).
