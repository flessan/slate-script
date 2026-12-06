+++
title = "Documentation"
description = "Launch TTY tools and prepare repeatable Linux sessions."
template = "page.html"
+++

Slate Script is a lightweight tool launcher and setup runner. It does not replace your shell or desktop environment. It checks for binaries, detects the host, prepares missing packages when needed, and launches programs as your normal user.

## Launch a tool

Start Yazi:

```sh
slate yazi
```

If `yazi` is present in `PATH`, Slate runs it immediately. If not, Slate detects your Linux distribution, architecture, and package manager, displays the package plan, and asks before installing. Type the command at your regular terminal prompt; do not start Slate first.

Use the built-in TTY tool picker:

```sh
slate tools
```

Move with the arrow keys and press Enter to launch a tool. The initial list is deliberately small: Yazi, btop, fastfetch, and fzf.

## Launch any binary

Slate can launch an installed binary even when it is not in the built-in templates:

```sh
slate nvim README.md
slate htop
slate firefox
```

Arguments are passed directly to the executable. If a binary is not found, Slate offers to install a package with the same name using the detected package manager. You can also install a package without launching it:

```sh
slate install ripgrep
```

A GUI program still requires a running display server. Installing Firefox does not automatically configure Xorg or Wayland.

## Interactive prompt

`slate` and `slate --help` show the command list. To open the optional prompt, use:

```sh
slate shell
```

The prompt is labelled `slate:~>` so it is not confused with your regular shell. Type `firefox` to launch a tool, or use `slate firefox` to call the normal Slate command from inside the prompt.

## Yazi

The Yazi template keeps the default installation lean. Yazi requires `file` for file-type detection; the default template installs only `yazi` and `file`:

```sh
slate yazi
```

Optional integrations are available separately:

```sh
slate install yazi --extras
```

The optional set includes FFmpeg for video thumbnails, 7-Zip for archives, jq for JSON previews, Poppler for PDF previews, fd and ripgrep for searching, fzf and zoxide for navigation, resvg for SVG previews, and ImageMagick for additional image formats. These extras are not required to launch Yazi. See the [official Yazi installation guide](https://yazi-rs.github.io/docs/installation/).

Yazi templates currently support pacman, xbps, and eopkg. On other package managers, Slate detects the system but does not silently add external repositories or choose an unofficial source. Follow the official guide for those systems.

## Other built-in tools

| Command | Purpose | Package |
| --- | --- | --- |
| `slate btop` | Resource monitor | `btop` |
| `slate fastfetch` | System information | `fastfetch` |
| `slate fzf` | Fuzzy finder | `fzf` |

Templates live in the root `tools.toml` file. The catalog contains metadata and package names; Slate does not embed copies of the applications.

## Host and package manager detection

Slate reads `/etc/os-release`, checks the system architecture, and searches for these package managers:

- pacman
- apt
- dnf
- zypper
- xbps-install
- apk
- eopkg

Slate shows the detected system, architecture, manager, package list, and install command before changing the system.

## Sudo behavior

Launching an installed tool does not use sudo. Installing a system package does. Slate asks for confirmation first and then calls sudo for the package manager only. If Slate is already running as root, it invokes the package manager directly.

Slate never stores the sudo password and never runs the whole launcher as root.

## Xorg session profiles

The existing Xorg session setup remains available:

```sh
slate init firefox
slate setup firefox.slate
slate run firefox.slate
```

The generated `.slate` profile declares packages, window manager arguments, and the application command. Slate checks dependencies, asks before installing, and backs up an existing `~/.xinitrc` before replacing it.

A profile does not contain arbitrary shell code:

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

## Command reference

| Command | Purpose |
| --- | --- |
| `slate NAME [ARGS...]` | Launch a binary or offer to install it |
| `slate tools` | Open the TTY tool picker |
| `slate shell` | Open the optional interactive command prompt |
| `slate install PACKAGE` | Install a package without launching it |
| `slate install yazi --extras` | Install Yazi optional integrations |
| `slate doctor` | Show detected host and common TTY tools |
| `slate init NAME` | Create a starter Xorg session |
| `slate setup FILE` | Prepare an Xorg session |
| `slate run FILE` | Launch a configured Xorg session |
| `slate startup enable` | Start Slate after tty1 login |
| `slate startup disable` | Remove the managed startup block |

## Install Slate

The shell installer is hosted on this project domain, not on `raw.githubusercontent.com`:

```sh
curl -fsSL https://slate.dotfiles.qzz.io/install.sh | sh
```

It writes to `~/.local/bin`, downloads a checksum-verified archive from GitHub Releases, and does not compile Rust on your machine. It also adds `~/.local/bin` to the shell startup file for Fish, Bash, or Zsh. The installer prints a `source` command to update the current terminal immediately; opening a new terminal also works. Then run `slate --help`.

## Current limits

- Linux only.
- Package installation is routed through a detected package manager; not every package is available in every distro repository.
- Yazi's template is currently limited to package managers with supported direct packages.
- Additional tools can be added as declarative entries in `tools.toml`; the catalogue is intentionally small.

## Cloudflare Pages

| Setting | Value |
| --- | --- |
| Build command | `zola build` |
| Build output directory | `public` |
| Root directory | `/` |

## Development

```sh
cargo test --locked
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
```

The project uses GitHub Actions for Rust checks and the Zola site build.
