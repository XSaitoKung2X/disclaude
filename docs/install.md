# Installation

disclaude is one binary. It needs no runtime, but Claude Code must be able to run it, so it has to be on your `PATH`.

After installing, run `disclaude setup` once, and add your Discord application ID as described in [discord.md](discord.md).

## Linux

### Ubuntu and Debian

Download `disclaude_<version>_amd64.deb` (or `_arm64.deb`) from the [latest release](https://github.com/XSaitoKung2X/disclaude/releases/latest) and install it:

```sh
sudo apt install ./disclaude_*_amd64.deb
disclaude setup
```

### Fedora, RHEL and openSUSE

```sh
sudo dnf install ./disclaude-*.x86_64.rpm   # or zypper install on openSUSE
disclaude setup
```

### Arch Linux and Manjaro

The AUR package `disclaude-bin` installs the release binary:

```sh
yay -S disclaude-bin   # or paru, or makepkg by hand
disclaude setup
```

The packages install `/usr/bin/disclaude`, the app menu entry `/usr/share/applications/disclaude.desktop` and its icon. They start nothing by themselves.

### Any other distribution

The install script downloads the static musl build for x86_64 or aarch64 into `~/.local/bin`:

```sh
curl -fsSL https://raw.githubusercontent.com/XSaitoKung2X/disclaude/main/packaging/install.sh | sh
```

Options as environment variables: `DISCLAUDE_VERSION=v0.1.0`, `DISCLAUDE_INSTALL_DIR=/some/dir`. The script verifies `SHA256SUMS` and installs nothing on a mismatch.

### App menu entry and autostart on Linux

Without a package, `disclaude setup` adds the app menu entry `~/.local/share/applications/disclaude.desktop` with its icon. It runs `disclaude app`, which starts disclaude and opens the dashboard.

Starting at login is off unless you turn it on: `setup` asks once, and the dashboard has a switch. It is an XDG autostart entry `~/.config/autostart/disclaude.desktop` that runs `disclaude start`. There is no systemd service. `setup` removes the systemd user service of disclaude 0.1.0 if it finds one, also when a package update already deleted the unit file.

As long as you have not closed disclaude with **Quit disclaude**, the first Claude Code event starts it in the background. After Quit it stays closed until you open it from the app menu or log in with autostart on.

## macOS

```sh
curl -fsSL https://raw.githubusercontent.com/XSaitoKung2X/disclaude/main/packaging/install.sh | sh
disclaude setup
```

The binaries are not notarized. The install script downloads with `curl`, which sets no quarantine flag, so Gatekeeper does not block it. If you download the archive in a browser, run `xattr -d com.apple.quarantine ~/.local/bin/disclaude` once.

`setup` adds `~/Applications/disclaude.app`, which starts disclaude and opens the dashboard. Starting at login is off unless you turn it on. It is a LaunchAgent in `~/Library/LaunchAgents/io.github.xsaitokung2x.disclaude.plist` that runs `disclaude start` once at login and does not keep anything running. macOS lists it under Login Items.

## Windows

In PowerShell:

```powershell
irm https://raw.githubusercontent.com/XSaitoKung2X/disclaude/main/packaging/install.ps1 | iex
disclaude setup
```

This installs `disclaude.exe` and `disclaudew.exe` into `%LOCALAPPDATA%\disclaude` and adds that folder to your user `PATH`. Open a new terminal afterwards. `setup` adds disclaude to the Start menu. `disclaudew.exe` runs disclaude without a console window; the Start menu entry and, if you turn it on, the login entry in `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` point to it.

Set `DISCLAUDE_NO_PATH=1` to keep your `PATH` unchanged.

## From source

You need Rust (stable) and Node.js 22.18 or newer:

```sh
git clone https://github.com/XSaitoKung2X/disclaude
cd disclaude
npm --prefix web ci && npm --prefix web run build
cargo install --path .
disclaude setup
```

`setup` adds the plugin marketplace from GitHub. If the repository is not reachable, for example before it is public, add it from the checkout instead. Pass the root of the checkout, where `.claude-plugin/marketplace.json` lives:

```sh
disclaude setup --marketplace "$PWD"
```

The marketplace then stays bound to that folder. To switch to GitHub later, run `disclaude uninstall` and `disclaude setup`, or `claude plugin marketplace remove disclaude` followed by `disclaude setup`.

## Several Claude Code configurations

If you use `CLAUDE_CONFIG_DIR`, run `disclaude setup` from a shell where it is set. Setup stores the path in `config.json` because the app menu entry and autostart do not see your shell environment. `disclaude doctor` warns when Claude Code and the daemon look at different directories.

## Updating

Install the new version the same way and run `disclaude setup` again. It restarts the daemon when its version differs and fixes autostart and statusline entries that point to an old binary.

## Uninstalling

```sh
disclaude uninstall
```

This closes disclaude, removes the app menu entry, autostart and the Claude Code plugin and restores your previous statusline. Your settings stay in the config and state directories (see [configuration.md](configuration.md)). Then remove the binary or the package.
