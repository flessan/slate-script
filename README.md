# Slate Script

Slate Script is a terminal-first Linux environment for people who want to use a TTY as their daily starting point without giving up ordinary Linux applications.

It is not a desktop environment, a dashboard, or a replacement shell. Slate starts as a small command environment, keeps normal Linux commands available, and uses versioned .slate files to prepare repeatable sessions.

The first target is Arch Linux and CachyOS.

## Current scope

- A readline-based terminal shell. Ordinary commands are executed by the user's login shell.
- Small Slate commands for setup, session launch, diagnostics, and login startup.
- Declarative .slate session files.
- Pacman package checks and installation with explicit confirmation.
- Safe ~/.xinitrc generation with timestamped backups and atomic writes.
- Optional startup on tty1 after the user logs in. This does not enable automatic login.
- Prebuilt x86_64 Linux releases, built by GitHub Actions rather than on the target laptop.

## Install

After the first GitHub Release has been published:

~~~sh
curl -fsSL https://raw.githubusercontent.com/flessan/slate-script/main/install.sh | sh
~~~

The installer downloads a prebuilt release into ~/.local/bin. It does not use sudo and does not compile anything on your machine.

Make sure ~/.local/bin is in your PATH.

## First session: Firefox on Xorg + Openbox

Create a starter file:

~~~sh
slate init firefox
~~~

Review firefox.slate. The generated example declares Xorg, Openbox, and Firefox.

Prepare the machine:

~~~sh
slate setup firefox.slate
~~~

Slate checks which packages are missing, asks before installing them with sudo pacman, and then configures ~/.xinitrc. If an existing file would be replaced, Slate asks first and keeps a timestamped backup.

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

Closing Firefox ends the X session and returns control to the text console.

## Start Slate after login

To start Slate automatically after a normal login on tty1:

~~~sh
slate startup enable
~~~

This adds a managed block to ~/.bash_profile or ~/.zprofile, depending on the current login shell. It only runs on tty1 and only when no graphical display is active.

Remove the block with:

~~~sh
slate startup disable
~~~

Slate does not configure getty autologin. You still enter your password normally.

## Slate shell

Run slate without arguments to enter the interactive shell.

Slate-specific commands:

| Command | Action |
| --- | --- |
| :help | Show Slate commands |
| :doctor | Check the host |
| :setup FILE | Prepare a declared session |
| :run FILE | Start the session |
| :startup enable | Start Slate on tty1 after login |
| :startup disable | Remove login startup |
| :exit | Leave Slate |

Other input is passed to your login shell. The cd command is handled by Slate so the current directory stays changed between commands.

## Safety and scope

- Package installation uses the system package manager and asks before invoking sudo.
- Slate never asks for or stores your sudo password.
- Existing configuration files are backed up before replacement.
- Generated shell commands are quoted from argument arrays; a .slate file is not evaluated as shell code.
- Automatic login is deliberately out of scope.
- Version 1 supports Arch-family systems, pacman, Xorg, and a user-selected window manager/application command.
- Slate does not install or configure a full desktop environment.

## Development

~~~sh
cargo run
cargo run -- init firefox
cargo test
cargo fmt --all
cargo clippy --all-targets -- -D warnings
~~~

The release workflow builds the executable on GitHub Actions. Target machines only download the resulting archive.

## Roadmap

- Better TUI navigation and file operations, informed by Yazi's interaction model.
- More session backends and application launch profiles.
- A general task/script runner with explicit, reviewable actions.
- Additional Linux distributions and package managers.
- AUR packaging after release artifacts and checksums are stable.

## License

MIT. See LICENSE.
