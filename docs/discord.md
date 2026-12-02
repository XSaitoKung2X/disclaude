# Discord

disclaude talks to the Discord desktop app over its local IPC socket, the same way games do. Nothing goes through a server of this project.

## Create the Discord application

Discord shows the name and images of an application you own. Creating one takes two minutes:

1. Open the [Discord Developer Portal](https://discord.com/developers/applications) and click **New Application**. The name you choose is the first line of the presence, for example "Claude Code" or "Coding".
2. Copy the **Application ID** from **General Information**.
3. Add it to `config.json` (see [configuration.md](configuration.md) for the location):

   ```json
   {
     "discord": { "clientId": "123456789012345678" }
   }
   ```

   The daemon picks up the change within a few seconds.
4. Optional but recommended: under **Rich Presence → Art Assets** upload the images from [`assets/mascot/png`](../assets/mascot/png). Keep the file names as asset keys (`mascot-coding`, `mascot-thinking`, …, `status-working`, `status-approval`, `status-reply`, `status-idle`). Discord can take a few minutes to show new assets.

Without step 4 the presence still works, just without images.

For the application icon under **General Information → App Icon** you can use [`assets/mascot/avatar/avatar-1024.png`](../assets/mascot/avatar/avatar-1024.png). It is opaque and keeps Dis inside the circle Discord crops to.

## What the presence shows

- **Name:** the name of your Discord application.
- **First line:** the current activity, for example "Writing code". With several sessions, the most important one wins: waiting for approval, then working, then waiting for your reply, then idle.
- **Second line:** rotates every 20 seconds between the session count, tokens today, the model and, if enabled, your plan limits.
- **Elapsed time** since the current activity started.
- **Large image:** the mascot in the pose of the activity. **Small image:** working, needs approval, waiting for you or idle.

You can change texts, images, the rotation and what is shown in the dashboard (`disclaude dashboard`, Settings) or in `config.json`.

Discord accepts at most one update every 15 seconds. disclaude sends the first change right away and then combines changes. When all sessions are gone, the presence is cleared after 60 seconds.

### Things that depend on Discord

- `presence.name` asks Discord to show a different name than the application name. Whether Discord honours it for your client has not been confirmed yet. If it does not, rename the application in the Developer Portal.
- An `https://` URL in `presence.images` can point to an animated GIF. Whether Discord animates it in the presence has not been confirmed yet. Uploaded assets are always static.

### Animated mascot

Turn on "Animated mascot in Discord" in the dashboard, or set `presence.animated` to `true`. The presence then uses the GIFs in [`assets/mascot/gif`](../assets/mascot/gif) from this repository instead of the uploaded images, so nothing has to be uploaded for them. Discord loads them through its image proxy. If your client shows them as still images, Discord does not play GIFs there, and the option makes no difference except for the source of the image. Changing the image with each update is no alternative, because Discord accepts an update at most every 15 seconds.

## Where disclaude looks for Discord

| Platform | Places |
|---|---|
| Linux | `$XDG_RUNTIME_DIR/discord-ipc-0..9`, then the Flatpak and Snap folders of known clients inside it (Discord, Canary, PTB, Vesktop, Equibop, ArmCord/Legcord), then every other `app/*` and `snap.*` folder there, then `$TMPDIR`, `/tmp` |
| macOS | `$TMPDIR/discord-ipc-0..9` |
| Windows | the named pipes `\\.\pipe\discord-ipc-0..9` |

On Linux and macOS a socket is only used when it belongs to your user. Known clients come before other Flatpak and Snap apps, and a `discord-ipc-N` socket in any other app folder is assumed to speak the Discord protocol. Discord Canary and PTB use the same sockets. If Discord starts after the daemon or restarts, disclaude reconnects on its own.

## Other Discord clients

- **Mods of the official client** (Vencord, Equicord, BetterDiscord, Replugged, OpenAsar) run inside it and use its socket. Nothing to set up.
- **Clients with their own Rich Presence server** (Vesktop, Equibop, Legcord, formerly ArmCord) open the same kind of socket. disclaude finds them natively, as Flatpak and as Snap. Enable Rich Presence (arRPC) in their settings if it is off.
- **Mobile clients** (Aliucord and similar) cannot be reached from a computer.
- **Web wrappers** without a Rich Presence server, such as WebCord, need arRPC like the browser.

## Discord in the browser

The browser version of Discord has no local socket. Two ways work:

- **[Vesktop](https://github.com/Vencord/Vesktop)** (desktop client) has arRPC built in. Enable it in Vesktop's settings.
- **[arRPC](https://github.com/OpenAsar/arrpc)** runs a local server that the browser extension or a client mod connects to. disclaude finds the socket it creates like the desktop app's.

## Check it

```sh
disclaude doctor
```

reports whether the application ID is set and whether a Discord socket was found.
