# Slate Script

**One command to launch a tool. One small template to handle its setup.**

Slate Script is a lightweight Linux tool launcher and setup runner. Type a binary name, and Slate will:

1. Check whether the binary is already installed.
2. Detect the Linux distribution, CPU architecture, and available package manager.
3. If the tool is missing, show the package plan and ask before installing it.
4. Launch the binary as your normal user.

Slate does not replace Bash, Zsh, a desktop environment, or a window manager. It coordinates setup and launch tasks from the TTY, while leaving the actual applications and system tools independent.

The first-class target is Linux. Arch Linux and CachyOS receive the most complete tool templates.

## Use it

Launch a registered TTY tool directly:

~~~sh
slate yazi
~~~

If Yazi is already installed, Slate starts it immediately. If it is missing, Slate detects the host and package manager, shows the packages it plans to install, asks for confirmation, and invokes sudo only for the package installation.

Open the compact keyboard-driven picker:

~~~sh
slate tools
~~~

The initial templates are intentionally small:

| Tool | Purpose |
| --- | --- |
| `yazi` | Terminal file manager |
| `btop` | Resource monitor |
| `fastfetch` | System information |
| `fzf` | Fuzzy finder |

The templates live in [tools.toml](tools.toml). Adding a supported tool is a data change, not a new application-specific Rust module.

## Any binary

Existing binaries can be launched through Slate, even if they are not in the built-in templates:

~~~sh
slate htop
slate nvim
slate firefox
~~~

Slate passes arguments through to the selected binary:

~~~sh
slate yazi ~/Downloads
slate nvim README.md
~~~

If an unknown binary is missing, Slate tries the same package name with the detected package manager after showing the plan and asking for confirmation. Package names are validated and passed as argument arrays; they are never evaluated as shell code.

Graphical programs such as Firefox still need a working Xorg or Wayland display. Slate does not create a display server just because a GUI binary is installed.

Install a package without launching it:

~~~sh
slate install ripgrep
~~~

## Yazi installation

Yazi requires `file` for file-type detection. Slate's default Yazi template installs only the required base packages:

~~~sh
slate yazi
~~~

Optional preview and search integrations are deliberately not installed by default, to keep the initial setup light. Request them explicitly:

~~~sh
slate install yazi --extras
~~~

The optional set follows Yazi's installation guide: FFmpeg, 7-Zip, jq, Poppler, fd, ripgrep, fzf, zoxide, resvg, and ImageMagick. These are convenience integrations, not requirements for launching Yazi. See the [official Yazi installation guide](https://yazi-rs.github.io/docs/installation/).

Yazi templates currently support package managers where the project documents a straightforward package route: pacman, xbps, and eopkg. Other systems are detected, but Slate asks you to follow the official Yazi guide rather than silently adding third-party repositories.

## Package manager and privilege detection

Slate checks `/etc/os-release`, the machine architecture, and the available package manager. The current package adapters are:

- pacman
- apt
- dnf
- zypper
- xbps-install
- apk
- eopkg

For generic package installation, Slate uses the detected manager. It never requests elevation when launching an application. It invokes `sudo` only for a system package operation, and only after showing the package list and getting confirmation. When Slate is already running as root, it does not call sudo again.

Package-manager availability does not guarantee that every package exists in every distribution's configured repositories. The Yazi template has an explicit manager allowlist to avoid guessing about external repositories.

## Session profiles

The original session setup is still available for minimal Xorg sessions:

~~~sh
slate init firefox
slate setup firefox.slate
slate run firefox.slate
~~~

The generated profile describes packages, a window manager, and an application command. Slate checks dependencies, asks before installing missing packages, and backs up an existing `~/.xinitrc` before replacing it.

A profile is TOML, not an arbitrary shell script:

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

## Commands

| Command | Purpose |
| --- | --- |
| `slate NAME [ARGS...]` | Launch an installed binary, or offer to install it |
| `slate tools` | Open the TTY tool picker |
| `slate install PACKAGE` | Install a package without launching it |
| `slate install yazi --extras` | Install Yazi and optional preview/search integrations |
| `slate doctor` | Detect the host and check common TTY tools |
| `slate init NAME` | Create a starter Xorg session profile |
| `slate setup FILE` | Install profile packages and configure Xorg |
| `slate run FILE` | Start the configured session |
| `slate startup enable` | Start the Slate prompt after normal tty1 login |
| `slate startup disable` | Remove the managed login block |

Run `slate` without arguments to enter the command prompt. Normal Linux shell commands continue to work there; registered TTY tools can also be typed directly.

## Install Slate

The installer is served from the project domain and downloads a prebuilt binary into `~/.local/bin`; it does not compile Rust on the laptop:

~~~sh
curl -fsSL https://slate-script.pages.dev/install.sh | sh
~~~

The install script is served by this project website. It downloads a checksum-verified prebuilt Linux archive from the latest GitHub Release; the script itself is no longer fetched from raw.githubusercontent.com. No Rust compilation is required on the target machine.

To publish the first prebuilt release, open **Actions → Release → Run workflow** and keep the default tag `v0.1.0`. The installer becomes usable once that release finishes.

## Development

~~~sh
cargo test --locked
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
~~~

The Rust checks and release builds run on GitHub Actions.

## Website

The documentation site uses Zola. Cloudflare Pages settings:

- Build command: `zola build`
- Build output directory: `public`
- Root directory: `/`

## License

MIT.
