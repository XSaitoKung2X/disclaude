# Dis, the disclaude mascot

Dis is a small terminal window with a cursor for an eye. There is one pose per activity in `svg/` and `png/`, and four status icons for the small Discord image. `avatar/` holds a square, non-transparent profile picture (`avatar-1024.png`, `avatar-512.png`) for the Discord application. `gif/` holds the same poses as looping GIFs (256 px, 80 ms per frame) with the motion of the dashboard, for `presence.animated`.

The drawings come from `web/src/mascot.ts`. Regenerate them with:

```sh
npm --prefix web run render:mascot
```

The PNG file names are the asset keys the presence uses by default. Upload them to your Discord application as described in [docs/discord.md](../../docs/discord.md).

Dis is an original character of this project and licensed under the MIT license like the code. It is not related to the Claude logo or the official Claude Code mascot.
