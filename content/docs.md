+++
title = "Documentation"
description = "Install Slate Script and prepare a TTY-first Linux session."
template = "page.html"
+++

Slate Script keeps the setup in one place. A profile declares the packages and the session command; Slate checks the machine, installs what is missing, writes the X session configuration, and starts it from a TTY.

The first version targets **Arch Linux and CachyOS**, using **pacman + Xorg**.

## Install

The prebuilt installer is designed to download a binary into `~/.local/bin`. It does not compile Rust on your laptop and does not need root privileges for the installation itself.

```sh
curl -fsSL https://raw.githubusercontent.com/flessan/slate-script/main/install.sh | sh
```

**Release status:** the installer requires a published GitHub Release. The first binary release has not been published yet, so this command is not usable until that release is available.

After installing, ensure `~/.local/bin` is in your `PATH`.

## Prepare a Firefox session

Create a starter profile:

```sh
slate init firefox
```

This writes `firefox.slate` in the current directory. Review it before applying anything.

Prepare the system:

```sh
slate setup firefox.slate
```

Slate checks which packages are missing, then asks before running `sudo pacman -S --needed`. The example installs:

- `xorg-server`
- `xorg-xinit`
- `openbox`
- `firefox`

Slate then prepares `~/.xinitrc`. If a file already exists and differs, Slate asks before replacing it and creates a timestamped backup. Symbolic links are refused.

Start the session from a real TTY:

```sh
slate run firefox.slate
```

This runs `startx`. The generated session is intentionally small:

```sh
#!/bin/sh
openbox-session &
exec firefox
```

When Firefox closes, X exits and control returns to the text console.

## Profile format

A profile is TOML with a `.slate` extension:

```toml
version = 1
name = "firefox"
description = "A minimal Xorg session that starts Firefox."

[packages]
manager = "pacman"
install = ["xorg-server", "xorg-xinit", "openbox", "firefox"]

[session]
backend = "x11"
window_manager = ["openbox-session"]
command = ["firefox"]
```

In version 1:

- `packages.manager` must be `pacman`.
- `session.backend` must be `x11`.
- `window_manager` and `command` are argument arrays, not shell snippets.
- A profile does not execute arbitrary shell code.

That keeps the first profile format predictable and reviewable. More session backends and reusable setup actions can be added without turning a profile into an unrestricted shell script.

## Start Slate after login

To start the Slate command prompt after a normal login on tty1:

```sh
slate startup enable
```

This adds a managed block to `~/.bash_profile` or `~/.zprofile`. It only runs on tty1 and only when no graphical display is active. It does not enable automatic login or change your getty configuration.

Remove the block with:

```sh
slate startup disable
```

## Commands

| Command | Purpose |
| --- | --- |
| `slate init NAME` | Create a starter profile |
| `slate setup FILE` | Install declared packages and prepare the X session |
| `slate run FILE` | Start the configured session with `startx` |
| `slate doctor` | Check host requirements |
| `slate startup enable` | Start the Slate prompt after login on tty1 |
| `slate startup disable` | Remove the managed startup block |

The interactive prompt also accepts ordinary commands through the user's login shell. Slate is a setup and session runner; it does not replace the system shell or desktop environment.

## Current limits

- Arch-based distributions and pacman only.
- Xorg sessions only.
- A profile can declare packages and the window-manager/application commands, but the general reusable action system is still being developed.
- AUR packaging and the first prebuilt release are not available yet.

## Cloudflare Pages

For this repository, use:

| Setting | Value |
| --- | --- |
| Build command | `zola build` |
| Build output directory | `public` |
| Root directory | `/` |

The repository includes `zola.toml`, which is the configuration file Zola expects. Change `base_url` in that file if your Pages project uses a different public URL.

## Development

```sh
cargo test --locked
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
```

The Rust CI and release builds run on GitHub Actions, keeping compilation off the target laptop.

## License

MIT.
