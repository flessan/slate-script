# Slate Script

**Prepare and launch a TTY-first Linux session from one readable profile.**

Slate Script puts the repetitive parts of a minimal Linux setup in one place: declare the packages you need, prepare the session configuration, and launch the application from a text console.

It is a setup and session runner that works alongside your existing Linux shell and desktop choices. It is not a replacement shell or a desktop environment.

The first target is Arch Linux and CachyOS.

## What it does today

- Reads a versioned `.slate` TOML profile.
- Checks declared packages and asks before installing missing packages with pacman.
- Generates `~/.xinitrc` for an Xorg session.
- Backs up an existing configuration before replacing it.
- Starts the prepared session with `startx` from a real TTY.
- Can optionally start the Slate command prompt after a normal tty1 login.

Version 1 supports pacman and Xorg. The general reusable action system, additional session backends, AUR packaging, and first prebuilt release are still in development.

## Website and documentation

The project site is built with Zola. For Cloudflare Pages use:

- Build command: `zola build`
- Build output directory: `public`
- Root directory: `/`

## Install

A user-local installer is provided:

~~~sh
curl -fsSL https://raw.githubusercontent.com/flessan/slate-script/main/install.sh | sh
~~~

It downloads a prebuilt binary into `~/.local/bin` and does not compile on the target laptop. This command will work after the first GitHub Release has been published. There is no published binary release yet.

## First session: Firefox on Xorg + Openbox

Create a starter profile:

~~~sh
slate init firefox
~~~

Review `firefox.slate`, then prepare the machine:

~~~sh
slate setup firefox.slate
~~~

Slate checks for missing packages and asks before invoking `sudo pacman -S --needed`. The example includes Xorg, xinit, Openbox, and Firefox. Slate then prepares `~/.xinitrc`; an existing file is backed up before replacement, and confirmation is required.

Start the session from a real TTY:

~~~sh
slate run firefox.slate
~~~

The generated X session is intentionally small:

~~~sh
#!/bin/sh
openbox-session &
exec firefox
~~~

Closing Firefox exits the X session and returns to the text console.

## Profile format

~~~toml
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
~~~

Version 1 accepts argument arrays for the window manager and application command. It does not evaluate arbitrary shell text from a profile.

## Commands

| Command | Purpose |
| --- | --- |
| `slate init NAME` | Create a starter profile |
| `slate setup FILE` | Install packages and prepare the X session |
| `slate run FILE` | Launch the configured session |
| `slate doctor` | Check host requirements |
| `slate startup enable` | Start the Slate prompt after login on tty1 |
| `slate startup disable` | Remove the managed startup block |

The interactive prompt also passes ordinary Linux commands to the user's login shell. The prompt is a convenience for running Slate commands and system commands together, not a replacement for Bash, Zsh, or another shell.

## Safety

- Slate never asks for or stores your sudo password.
- Package installation is shown and confirmed before sudo is invoked.
- Generated configuration is written atomically.
- Existing `~/.xinitrc` and login profile files are backed up before replacement.
- Symbolic links are not followed when replacing configuration files.
- Automatic login is not enabled.

## Development

~~~sh
cargo test --locked
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
~~~

Rust checks and release builds run on GitHub Actions so a target machine does not need to compile Slate.

## License

MIT.
