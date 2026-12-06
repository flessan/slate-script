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

If Yazi is already installed, Slate starts it immediately. If it is missing, Slate detects the host and package manager, shows the packages it plans to install, asks for confirmation, and invokes sudo only for the package installation. Run these commands directly in your normal terminal; you do not need to start a Slate prompt first.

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

When a graphical app such as Firefox is launched from a text-only TTY, Slate prepares a minimal Xorg + Openbox session. You can launch several applications in one command, for example `slate firefox yazi`. GUI apps open as normal windows; TTY tools open in their own `xterm` windows. Slate checks all required packages, asks once before installing or changing `~/.xinitrc`, and keeps a timestamped backup of an existing file. The session stays alive until every launched application closes, then returns to the original TTY. The first automatic GUI package mappings are Firefox and Chromium; TTY tools use their `tools.toml` package definitions.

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

For generic package installation, Slate uses the detected manager. Applications always run as your regular user. The first GUI launch from a text-only TTY may request `sudo` once to install Xorg, Openbox, and the application; Slate then launches the app without root privileges. On CachyOS, Slate asks once, then runs pacman with `--noconfirm` so the package manager does not repeat the same approval prompt.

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
| `slate NAME [APP...]` | Launch one or more applications in a shared graphical session when needed |
| `slate tools` | Open the TTY tool picker |
| `slate shell` | Open the optional interactive command prompt |
| `slate install PACKAGE` | Install a package without launching it |
| `slate install yazi --extras` | Install Yazi and optional preview/search integrations |
| `slate update` | Download and install the latest verified Slate release |
| `slate uninstall` | Remove Slate and installer-managed shell integration |
| `slate about` | Show project, documentation, and support links |
| `slate doctor` | Detect the host and check common TTY tools |
| `slate init NAME` | Create a starter Xorg session profile |
| `slate setup FILE` | Install profile packages and configure Xorg |
| `slate run FILE` | Start the configured session |
| `slate startup enable` | Start the Slate prompt after normal tty1 login |
| `slate startup disable` | Remove the managed login block |

Run `slate` to open the interactive dashboard. Use the arrow keys and Enter to browse tools, launch an application, install a package, or check the system. `slate shell` opens the same dashboard, while `slate --help` prints the command reference. You can also type `slate slate shell`; Slate recognizes the repeated prefix instead of trying to install a package named `slate`.

From a text-only TTY, a GUI launch starts Xorg and Openbox automatically. For mixed launches such as `slate firefox yazi`, Slate opens Firefox directly and runs Yazi inside a separate xterm window. The graphical session returns to the original TTY after all launched windows are closed.

## Install Slate

The installer is served from the project domain and downloads a prebuilt binary into `~/.local/bin`; it does not compile Rust on the laptop:

~~~sh
curl -fsSL https://slate.dotfiles.qzz.io/install.sh | sh
~~~

The installer downloads and verifies a prebuilt Linux archive, then uses `sudo` only to place the executable at `/usr/local/bin/slate`. That directory is normally already in the system PATH, so no manual PATH editing or shell restart is needed. The installer itself runs as your regular user. When `sudo` is unavailable, it falls back to `~/.local/bin` and configures your shell PATH.

## Update Slate

Open the dashboard and choose **Update Slate**, or run:

~~~sh
slate update
~~~

Slate checks GitHub Releases when the interactive dashboard opens, at most once every 24 hours. An available update appears in the machine panel; offline checks fail silently. The updater downloads the latest Linux archive, verifies its SHA-256 checksum, and replaces the currently running installation path. It does not switch a per-user install into a system-wide install.

## About and support

Choose **About & support** in the dashboard or run `slate about`. It shows the project website, manual, source repository, and the developer's support page. The donation link is also available from that screen.

## Uninstall Slate

Choose **Uninstall Slate** in the dashboard or run:

~~~sh
slate uninstall
~~~

Slate removes only the executable currently running and installer-managed PATH/startup entries. It asks for confirmation and uses sudo only when the binary is in a protected system directory. Your `~/.xinitrc`, timestamped backups, and `.slate` profiles are preserved. Modified Fish configuration is also kept rather than being deleted automatically.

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
