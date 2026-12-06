use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use crossterm::{
    cursor::{Hide, Show},
    event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{
    backend::CrosstermBackend,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap},
    Frame, Terminal,
};
use serde::Deserialize;
use std::{
    env,
    ffi::{OsStr, OsString},
    fs::{self, OpenOptions},
    io::{self, IsTerminal, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const START_MARKER: &str = "# >>> slate-script >>>";
const END_MARKER: &str = "# <<< slate-script <<<";

#[derive(Debug, Parser)]
#[command(name = "slate", version, about = "A terminal-first Linux environment")]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Create a starter .slate session file.
    Init {
        name: String,
        #[arg(long)]
        force: bool,
    },
    /// Install declared packages and safely configure ~/.xinitrc.
    Setup {
        file: PathBuf,
        #[arg(short = 'y', long)]
        yes: bool,
    },
    /// Start the X session configured by a .slate file.
    Run { file: PathBuf },
    /// Check the host for the tools Slate needs.
    Doctor,
    /// Open Slate's interactive command prompt.
    Shell,
    /// Start or stop Slate after logging in on tty1.
    Startup {
        #[command(subcommand)]
        action: StartupAction,
    },
    /// Open a keyboard-driven picker for supported TTY tools.
    Tools,
    /// Install a package through the detected system package manager.
    Install {
        package: String,
        /// Include optional preview and search integrations for Yazi.
        #[arg(long)]
        extras: bool,
        /// Skip the confirmation prompt.
        #[arg(short = 'y', long)]
        yes: bool,
    },
    /// Download and install the latest verified Slate release.
    Update,
    /// Remove Slate and its installer-managed shell integration.
    Uninstall,
    /// Show project information and support links.
    About,
    #[command(external_subcommand)]
    External(Vec<OsString>),
}
#[derive(Debug, Subcommand)]
enum StartupAction {
    Enable {
        #[arg(long, default_value = "/dev/tty1")]
        tty: String,
    },
    Disable,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SlateFile {
    version: u32,
    name: String,
    description: Option<String>,
    packages: PackageConfig,
    session: SessionConfig,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PackageConfig {
    manager: String,
    install: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SessionConfig {
    backend: String,
    window_manager: Vec<String>,
    command: Vec<String>,
}

fn main() {
    if let Err(error) = run() {
        eprintln!("slate: {error:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Some(Commands::Init { name, force }) => init_profile(&name, force),
        Some(Commands::Setup { file, yes }) => setup_profile(&file, yes),
        Some(Commands::Run { file }) => run_profile(&file),
        Some(Commands::Doctor) => doctor(),
        Some(Commands::Shell) => run_interactive(TuiScreen::Home),
        Some(Commands::Startup { action }) => match action {
            StartupAction::Enable { tty } => update_startup(true, &tty),
            StartupAction::Disable => update_startup(false, "/dev/tty1"),
        },
        Some(Commands::Tools) => run_interactive(TuiScreen::Tools),
        Some(Commands::Install {
            package,
            extras,
            yes,
        }) => install_named_package(&package, extras, yes),
        Some(Commands::Update) => update_slate(),
        Some(Commands::Uninstall) => uninstall_slate(),
        Some(Commands::About) => print_about(),
        Some(Commands::External(args)) => dispatch_external(&args),
        None => run_interactive(TuiScreen::Home),
    }
}

fn init_profile(name: &str, force: bool) -> Result<()> {
    if name.is_empty()
        || !name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
    {
        bail!("Use only letters, numbers, hyphens, or underscores in the script name");
    }

    let path = env::current_dir()?.join(format!("{name}.slate"));
    if path.exists() && !force {
        bail!(
            "{} already exists; use --force to replace it (a backup will be kept)",
            path.display()
        );
    }

    if path.exists() {
        backup_file(&path)?;
    }

    let contents = format!(
        r#"version = 1
name = "{name}"
description = "A minimal Xorg session that starts Firefox."

[packages]
manager = "pacman"
install = ["xorg-server", "xorg-xinit", "openbox", "firefox"]

[session]
backend = "x11"
window_manager = ["openbox-session"]
command = ["firefox"]
"#
    );

    fs::write(&path, contents).with_context(|| format!("Could not write {}", path.display()))?;
    println!("Created {}", path.display());
    println!("Review the file, then run: slate setup {}", path.display());
    Ok(())
}

fn read_profile(path: &Path) -> Result<SlateFile> {
    let source =
        fs::read_to_string(path).with_context(|| format!("Could not read {}", path.display()))?;
    read_profile_from_str(&source)
        .with_context(|| format!("Invalid Slate script: {}", path.display()))
}

fn read_profile_from_str(source: &str) -> Result<SlateFile> {
    let profile: SlateFile = toml::from_str(source)?;
    validate_profile(&profile)?;
    Ok(profile)
}

fn validate_profile(profile: &SlateFile) -> Result<()> {
    if profile.version != 1 {
        bail!(
            "Unsupported .slate version {}; this build supports version 1",
            profile.version
        );
    }

    if profile.name.is_empty()
        || !profile
            .name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
    {
        bail!("The script name may contain only letters, numbers, hyphens, and underscores");
    }

    if profile.packages.manager != "pacman" {
        bail!("Version 1 supports the pacman package manager only");
    }

    if profile.packages.install.is_empty() {
        bail!("packages.install must contain at least one package");
    }

    for package in &profile.packages.install {
        if package.is_empty()
            || package.starts_with('-')
            || !package
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || "._+-@".contains(ch))
        {
            bail!("Invalid package name in packages.install: {package:?}");
        }
    }

    if profile.session.backend != "x11" {
        bail!("Version 1 supports the x11 session backend only");
    }

    validate_argv("session.window_manager", &profile.session.window_manager)?;
    validate_argv("session.command", &profile.session.command)?;
    Ok(())
}

fn validate_argv(label: &str, argv: &[String]) -> Result<()> {
    if argv.is_empty() {
        bail!("{label} must not be empty");
    }

    for arg in argv {
        if arg.is_empty() || arg.chars().any(char::is_control) {
            bail!("{label} contains an empty argument or control character");
        }
    }
    Ok(())
}

fn setup_profile(path: &Path, assume_yes: bool) -> Result<()> {
    let profile = read_profile(path)?;
    if let Some(description) = &profile.description {
        println!("{description}");
    }

    if !is_arch_family() {
        bail!("This setup currently supports Arch Linux, CachyOS, and Arch-based systems");
    }
    if !command_exists("pacman") {
        bail!("pacman was not found in PATH");
    }

    let missing: Vec<String> = profile
        .packages
        .install
        .iter()
        .filter(|package| !package_installed(package))
        .cloned()
        .collect();

    if missing.is_empty() {
        println!("All declared packages are already installed.");
    } else {
        println!("Packages to install: {}", missing.join(" "));
        if !confirm("Install these packages with sudo pacman?", assume_yes)? {
            bail!("Package installation cancelled");
        }
        if !command_exists("sudo") {
            bail!("sudo was not found; install the packages manually, then run setup again");
        }

        let status = Command::new("sudo")
            .arg("pacman")
            .arg("-S")
            .arg("--needed")
            .args(&missing)
            .status()
            .context("Could not start sudo pacman")?;

        if !status.success() {
            bail!("pacman exited with status {status}");
        }
    }

    let xinitrc = render_xinitrc(&profile);
    write_xinitrc(&xinitrc, assume_yes)?;
    println!(
        "Session configured. Start it with: slate run {}",
        path.display()
    );
    Ok(())
}

fn package_installed(package: &str) -> bool {
    Command::new("pacman")
        .args(["-Q", package])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn render_xinitrc(profile: &SlateFile) -> String {
    format!(
        "#!/bin/sh\n# Generated by Slate Script. Edit the .slate source instead.\n\
if [ -d /etc/X11/xinit/xinitrc.d ]; then\n\
    for f in /etc/X11/xinit/xinitrc.d/*; do\n\
        [ -x \"$f\" ] && . \"$f\"\n\
    done\n\
    unset f\n\
fi\n\
{} &\nexec {}\n",
        shell_quote_argv(&profile.session.window_manager),
        shell_quote_argv(&profile.session.command)
    )
}

fn shell_quote_argv(argv: &[String]) -> String {
    argv.iter()
        .map(|arg| format!("'{}'", arg.replace('\'', "'\\''")))
        .collect::<Vec<_>>()
        .join(" ")
}

fn write_xinitrc(contents: &str, assume_yes: bool) -> Result<()> {
    let path = home_dir()?.join(".xinitrc");

    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            bail!(
                "{} is a symbolic link; refusing to replace it",
                path.display()
            );
        }
        Ok(_) => {
            let current = fs::read_to_string(&path)
                .with_context(|| format!("Could not read {}", path.display()))?;
            if current == contents {
                println!("~/.xinitrc is already configured.");
                return Ok(());
            }

            if !confirm(
                "Replace ~/.xinitrc? Slate will keep a timestamped backup first.",
                assume_yes,
            )? {
                bail!("Configuration update cancelled");
            }

            let backup = backup_file(&path)?;
            println!("Backup created at {}", backup.display());
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(error).with_context(|| format!("Could not inspect {}", path.display()));
        }
    }

    atomic_write(&path, contents.as_bytes(), 0o755)?;
    println!("Wrote {}", path.display());
    Ok(())
}

fn start_x_session(session_name: &str) -> Result<()> {
    if !io::stdin().is_terminal() {
        bail!("A local TTY is required to start Xorg. Run Slate from tty1, not over SSH or a pipe.");
    }
    if env::var_os("DISPLAY").is_some() || env::var_os("WAYLAND_DISPLAY").is_some() {
        bail!("A graphical display is already active; launch the application directly from that desktop.");
    }
    if !command_exists("startx") {
        bail!("startx is still unavailable after installing xorg-xinit.");
    }

    println!("Starting {session_name} on this TTY.");
    println!("Close the application to return to the text console.");
    let status = Command::new("startx")
        .status()
        .context("Could not start startx")?;
    if !status.success() {
        bail!("startx exited with status {status}");
    }
    Ok(())
}

fn run_profile(path: &Path) -> Result<()> {
    let profile = read_profile(path)?;
    let expected = render_xinitrc(&profile);
    let xinitrc = home_dir()?.join(".xinitrc");
    let current = fs::read_to_string(&xinitrc)
        .with_context(|| format!("{} is missing; run slate setup first", xinitrc.display()))?;

    if current != expected {
        bail!(
            "~/.xinitrc does not match {}; run slate setup {} first",
            path.display(),
            path.display()
        );
    }

    start_x_session(&profile.name)
}

fn confirm(question: &str, assume_yes: bool) -> Result<bool> {
    if assume_yes {
        return Ok(true);
    }
    if !io::stdin().is_terminal() {
        bail!("Confirmation needs an interactive terminal; use --yes to approve explicitly");
    }

    print!("{question} [y/N] ");
    io::stdout().flush()?;
    let mut answer = String::new();
    io::stdin().read_line(&mut answer)?;
    Ok(matches!(
        answer.trim().to_ascii_lowercase().as_str(),
        "y" | "yes"
    ))
}

#[derive(Debug, Deserialize)]
struct ToolCatalog {
    version: u32,
    tools: Vec<ToolTemplate>,
}

#[derive(Debug, Clone, Deserialize)]
struct ToolTemplate {
    name: String,
    binary: String,
    description: String,
    packages: Vec<String>,
    #[serde(default)]
    optional_packages: Vec<String>,
    package_managers: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct LaunchCommand {
    binary: String,
    arguments: Vec<String>,
}

#[derive(Debug)]
struct HostInfo {
    distro_id: String,
    distro_name: String,
    architecture: String,
    package_manager: Option<PackageManager>,
}

#[derive(Debug, Clone, Copy)]
struct PackageManager {
    id: &'static str,
    executable: &'static str,
}

const PACKAGE_MANAGERS: &[PackageManager] = &[
    PackageManager {
        id: "pacman",
        executable: "pacman",
    },
    PackageManager {
        id: "apt",
        executable: "apt-get",
    },
    PackageManager {
        id: "dnf",
        executable: "dnf",
    },
    PackageManager {
        id: "zypper",
        executable: "zypper",
    },
    PackageManager {
        id: "xbps",
        executable: "xbps-install",
    },
    PackageManager {
        id: "apk",
        executable: "apk",
    },
    PackageManager {
        id: "eopkg",
        executable: "eopkg",
    },
];

fn load_tool_catalog() -> Result<ToolCatalog> {
    let catalog: ToolCatalog = toml::from_str(include_str!("../tools.toml"))
        .context("Could not read the built-in tools.toml catalog")?;
    if catalog.version != 1 {
        bail!("Unsupported tools.toml version {}", catalog.version);
    }
    Ok(catalog)
}

fn detect_host() -> Result<HostInfo> {
    let release = fs::read_to_string("/etc/os-release")
        .context("Could not read /etc/os-release; Slate currently targets Linux")?;
    let mut values = std::collections::HashMap::new();

    for line in release.lines() {
        if let Some((key, value)) = line.split_once('=') {
            let value = value.trim().trim_matches('"').trim_matches('\'');
            values.insert(key.to_string(), value.to_string());
        }
    }

    let distro_id = values
        .get("ID")
        .cloned()
        .unwrap_or_else(|| "unknown".to_string())
        .to_ascii_lowercase();
    let distro_name = values
        .get("PRETTY_NAME")
        .cloned()
        .unwrap_or_else(|| distro_id.clone());

    let package_manager = PACKAGE_MANAGERS
        .iter()
        .copied()
        .find(|manager| command_exists(manager.executable));

    Ok(HostInfo {
        distro_id,
        distro_name,
        architecture: env::consts::ARCH.to_string(),
        package_manager,
    })
}

fn print_host(host: &HostInfo) {
    println!(
        "System:           {} ({})",
        host.distro_name, host.distro_id
    );
    println!("Architecture:     {}", host.architecture);
    println!(
        "Package manager:  {}",
        host.package_manager
            .map(|manager| manager.id)
            .unwrap_or("not detected")
    );
}

fn is_root() -> bool {
    #[cfg(unix)]
    {
        unsafe { libc::geteuid() == 0 }
    }
    #[cfg(not(unix))]
    {
        false
    }
}

fn validate_package_name(package: &str) -> Result<()> {
    if package.is_empty()
        || package.starts_with('-')
        || !package
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || "._+@:-".contains(ch))
    {
        bail!("Invalid package name: {package:?}");
    }
    Ok(())
}

fn package_manager_args(manager: PackageManager, packages: &[String]) -> Vec<String> {
    let mut args = match manager.id {
        "pacman" => vec!["-S".to_string(), "--needed".to_string(), "--noconfirm".to_string()],
        "apt" => vec!["install".to_string()],
        "dnf" => vec!["install".to_string()],
        "zypper" => vec!["install".to_string()],
        "xbps" => vec!["-S".to_string()],
        "apk" => vec!["add".to_string()],
        "eopkg" => vec!["install".to_string()],
        _ => Vec::new(),
    };
    args.extend(packages.iter().cloned());
    args
}

fn install_packages(host: &HostInfo, packages: &[String], assume_yes: bool) -> Result<()> {
    if packages.is_empty() {
        bail!("No packages were selected for installation");
    }
    let manager = host
        .package_manager
        .context("No supported package manager was detected on this system")?;

    for package in packages {
        validate_package_name(package)?;
    }

    let args = package_manager_args(manager, packages);
    if args.is_empty() {
        bail!("Unsupported package manager: {}", manager.id);
    }

    let mut preview = Vec::<String>::new();
    if !is_root() {
        preview.push("sudo".to_string());
    }
    preview.push(manager.executable.to_string());
    preview.extend(args.iter().cloned());

    println!("Detected system: {}", host.distro_name);
    println!("Detected architecture: {}", host.architecture);
    println!("Packages: {}", packages.join(" "));
    println!("Command: {}", preview.join(" "));

    if !confirm("Continue with package installation?", assume_yes)? {
        bail!("Installation cancelled");
    }

    let (program, command_args) = if is_root() {
        (manager.executable, args)
    } else {
        if !command_exists("sudo") {
            bail!("sudo is required to install system packages, but it was not found");
        }
        let mut sudo_args = vec![manager.executable.to_string()];
        sudo_args.extend(args);
        ("sudo", sudo_args)
    };

    let status = Command::new(program)
        .args(&command_args)
        .status()
        .with_context(|| format!("Could not start {program}"))?;

    if !status.success() {
        bail!("{program} exited with status {status}");
    }
    Ok(())
}

fn find_tool(name: &str) -> Result<Option<ToolTemplate>> {
    let catalog = load_tool_catalog()?;
    Ok(catalog
        .tools
        .into_iter()
        .find(|tool| tool.name == name || tool.binary == name))
}

fn packages_for_tool(
    tool: &ToolTemplate,
    host: &HostInfo,
    include_extras: bool,
) -> Result<Vec<String>> {
    let manager = host
        .package_manager
        .context("No supported package manager was detected")?;

    if !tool.package_managers.iter().any(|name| name == manager.id) {
        bail!(
            "{} is not configured for {} yet. See the official installation guide: https://yazi-rs.github.io/docs/installation/",
            tool.name,
            manager.id
        );
    }

    let mut packages = tool.packages.clone();
    if include_extras {
        packages.extend(tool.optional_packages.iter().cloned());
    }
    Ok(packages)
}

fn install_named_package(package: &str, extras: bool, assume_yes: bool) -> Result<()> {
    let host = detect_host()?;
    print_host(&host);

    if let Some(tool) = find_tool(package)? {
        let packages = packages_for_tool(&tool, &host, extras)?;
        println!("Tool:             {} — {}", tool.name, tool.description);
        install_packages(&host, &packages, assume_yes)?;
    } else {
        validate_package_name(package)?;
        install_packages(&host, &[package.to_string()], assume_yes)?;
    }

    Ok(())
}

fn command_is_available(command: &str) -> bool {
    if command.contains('/') {
        return Path::new(command).is_file();
    }
    command_exists(command)
}

fn requires_graphical_display(binary: &str) -> bool {
    matches!(
        Path::new(binary)
            .file_name()
            .and_then(OsStr::to_str)
            .unwrap_or(binary)
            .to_ascii_lowercase()
            .as_str(),
        "firefox" | "firefox-esr" | "chromium" | "chromium-browser"
            | "google-chrome" | "google-chrome-stable" | "brave" | "brave-browser"
            | "code" | "codium" | "obsidian" | "thunderbird"
            | "kitty" | "alacritty" | "wezterm" | "foot"
    )
}

fn graphical_app_package(binary: &str) -> Option<&'static str> {
    match Path::new(binary)
        .file_name()
        .and_then(OsStr::to_str)
        .unwrap_or(binary)
    {
        "firefox" => Some("firefox"),
        "chromium" | "chromium-browser" => Some("chromium"),
        "thunderbird" => Some("thunderbird"),
        "kitty" => Some("kitty"),
        "alacritty" => Some("alacritty"),
        "wezterm" => Some("wezterm"),
        "foot" => Some("foot"),
        _ => None,
    }
}

fn graphical_session_packages(
    commands: &[LaunchCommand],
    host: &HostInfo,
) -> Result<(Vec<String>, bool)> {
    let mut packages = vec![
        "xorg-server".to_string(),
        "xorg-xinit".to_string(),
        "openbox".to_string(),
        "mesa".to_string(),
    ];
    let needs_terminal = commands.iter().any(|command| !requires_graphical_display(&command.binary));

    if needs_terminal {
        packages.push("xterm".to_string());
    }

    for command in commands {
        if command_is_available(&command.binary) {
            continue;
        }

        if let Some(tool) = find_tool(&command.binary)? {
            packages.extend(packages_for_tool(&tool, host, false)?);
        } else if let Some(package) = graphical_app_package(&command.binary) {
            packages.push(package.to_string());
        } else {
            bail!(
                "Slate does not know how to install missing application {:?}. Install it first or add a package mapping to tools.toml.",
                command.binary
            );
        }
    }

    let mut unique = Vec::new();
    for package in packages {
        if !unique.contains(&package) {
            unique.push(package);
        }
    }

    Ok((unique, needs_terminal))
}

fn render_multi_app_xinitrc(commands: &[LaunchCommand]) -> Result<String> {
    if commands.is_empty() {
        bail!("A graphical session needs at least one application");
    }

    let mut script = String::from(
        r#"#!/bin/sh
# Generated by Slate Script. All launched applications control this session lifetime.
if [ -d /etc/X11/xinit/xinitrc.d ]; then
    for f in /etc/X11/xinit/xinitrc.d/*; do
        [ -x "$f" ] && . "$f"
    done
    unset f
fi
openbox-session &
wm_pid=$!
app_pids=""
"#,
    );

    for command in commands {
        let mut argv = Vec::new();
        if requires_graphical_display(&command.binary) {
            argv.push(command.binary.clone());
        } else {
            argv.extend(["xterm".to_string(), "-e".to_string(), command.binary.clone()]);
        }
        argv.extend(command.arguments.iter().cloned());
        script.push_str(&format!(
            "{} &\napp_pids=\"$app_pids $!\"\n",
            shell_quote_argv(&argv)
        ));
    }

    script.push_str(
        r#"for app_pid in $app_pids; do
    wait "$app_pid" || true
done
kill "$wm_pid" 2>/dev/null || true
"#,
    );
    Ok(script)
}

fn execute_binary(binary: &str, args: &[OsString]) -> Result<()> {
    let status = Command::new(binary)
        .args(args)
        .status()
        .with_context(|| format!("Could not launch {binary}"))?;
    if !status.success() {
        println!("{binary} exited with status {status}");
    }
    Ok(())
}

fn launch_named_tool(name: &str, args: &[OsString]) -> Result<()> {
    let has_display = env::var_os("DISPLAY").is_some() || env::var_os("WAYLAND_DISPLAY").is_some();
    if requires_graphical_display(name) && !has_display {
        let arguments = args
            .iter()
            .map(|argument| {
                argument
                    .to_str()
                    .map(str::to_string)
                    .context("GUI application arguments must be valid UTF-8")
            })
            .collect::<Result<Vec<_>>>()?;
        return launch_graphical_from_tty(&[LaunchCommand {
            binary: name.to_string(),
            arguments,
        }]);
    }

    if command_is_available(name) {
        return execute_binary(name, args);
    }

    let host = detect_host()?;
    let tool = find_tool(name)?;

    let packages = if let Some(tool) = &tool {
        packages_for_tool(tool, &host, false)?
    } else {
        validate_package_name(name)?;
        vec![name.to_string()]
    };

    if let Some(tool) = &tool {
        println!("{} — {}", tool.name, tool.description);
    } else {
        println!("{name} is not in Slate's tool templates.");
        println!("Trying the detected system package manager with the same package name.");
    }

    install_packages(&host, &packages, false)?;

    let binary = tool
        .as_ref()
        .map(|tool| tool.binary.as_str())
        .unwrap_or(name);

    if !command_is_available(binary) {
        bail!(
            "Installation finished, but executable {binary:?} was not found in PATH. Check the package contents or open a new login session."
        );
    }

    execute_binary(binary, args)
}

fn launch_graphical_from_tty(commands: &[LaunchCommand]) -> Result<()> {
    if !io::stdin().is_terminal() {
        bail!("Launching GUI applications from a text-only session requires a local TTY. Open Slate on tty1.");
    }
    if !is_arch_family() || !command_exists("pacman") {
        bail!("Automatic Xorg/Openbox setup currently supports Arch Linux, CachyOS, and Arch-based systems.");
    }

    let host = detect_host()?;
    let (packages, needs_terminal) = graphical_session_packages(commands, &host)?;
    let missing: Vec<String> = packages
        .iter()
        .filter(|package| !package_installed(package))
        .cloned()
        .collect();
    let xinitrc_contents = render_multi_app_xinitrc(commands)?;
    let xinitrc_path = home_dir()?.join(".xinitrc");
    let current_xinitrc = match fs::symlink_metadata(&xinitrc_path) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            bail!(
                "{} is a symbolic link; refusing to replace it",
                xinitrc_path.display()
            );
        }
        Ok(_) => Some(
            fs::read_to_string(&xinitrc_path)
                .with_context(|| format!("Could not read {}", xinitrc_path.display()))?,
        ),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => {
            return Err(error)
                .with_context(|| format!("Could not inspect {}", xinitrc_path.display()));
        }
    };
    let needs_xinitrc_update = current_xinitrc.as_deref() != Some(xinitrc_contents.as_str());
    let app_names = commands
        .iter()
        .map(|command| command.binary.as_str())
        .collect::<Vec<_>>()
        .join(", ");

    println!();
    println!("Slate will prepare a minimal Xorg session.");
    println!("Window manager: Openbox");
    println!("Applications: {app_names}");
    if needs_terminal {
        println!("Terminal windows: xterm (for TTY applications)");
    }
    if missing.is_empty() {
        println!("Packages: all required packages are already installed");
    } else {
        println!("Packages to install: {}", missing.join(" "));
    }
    if needs_xinitrc_update {
        println!("Session config: {} will be created or updated", xinitrc_path.display());
        if current_xinitrc.is_some() {
            println!("A timestamped backup will be created before replacing it.");
        }
    } else {
        println!("Session config: existing Slate session is ready");
    }
    println!("The session returns to Slate after every launched application window is closed.");

    if (!missing.is_empty() || needs_xinitrc_update)
        && !confirm("Prepare the graphical session and launch these applications?", false)?
    {
        bail!("Graphical session setup cancelled");
    }

    if !missing.is_empty() {
        install_packages(&host, &missing, true)?;
    }
    if needs_xinitrc_update {
        write_xinitrc(&xinitrc_contents, true)?;
    }

    for command in commands {
        if !command_is_available(&command.binary) {
            bail!("The packages were installed, but executable {:?} is still not available in PATH.", command.binary);
        }
    }

    start_x_session(&app_names)
}

fn is_launch_target(token: &str) -> Result<bool> {
    if token.starts_with('-') {
        return Ok(false);
    }
    if requires_graphical_display(token) || find_tool(token)?.is_some() {
        return Ok(true);
    }
    Ok(command_is_available(token))
}

fn parse_launch_commands(words: &[String]) -> Result<Vec<LaunchCommand>> {
    let words = if words.first().is_some_and(|word| word == "slate") {
        &words[1..]
    } else {
        words
    };

    let Some(first) = words.first() else {
        bail!("Enter an application name, such as firefox or yazi");
    };

    let mut commands = vec![LaunchCommand {
        binary: first.clone(),
        arguments: Vec::new(),
    }];

    for word in &words[1..] {
        if is_launch_target(word)? {
            commands.push(LaunchCommand {
                binary: word.clone(),
                arguments: Vec::new(),
            });
        } else if let Some(command) = commands.last_mut() {
            command.arguments.push(word.clone());
        }
    }

    Ok(commands)
}

fn launch_multiple_with_display(commands: &[LaunchCommand]) -> Result<()> {
    let needs_terminal = commands
        .iter()
        .any(|command| !requires_graphical_display(&command.binary));
    if needs_terminal && !command_exists("xterm") {
        bail!("A terminal emulator is needed to show TTY applications in separate windows. Install xterm first.");
    }

    let mut children = Vec::new();
    for command in commands {
        let mut process = if requires_graphical_display(&command.binary) {
            Command::new(&command.binary)
        } else {
            let mut process = Command::new("xterm");
            process.arg("-e").arg(&command.binary);
            process
        };
        process.args(&command.arguments);
        children.push(
            process
                .spawn()
                .with_context(|| format!("Could not launch {}", command.binary))?,
        );
    }

    // Keep Slate attached to the launched programs, but let each window run independently.
    for mut child in children {
        let _ = child.wait();
    }
    Ok(())
}

fn launch_words(words: &[String]) -> Result<()> {
    let commands = parse_launch_commands(words)?;
    if commands.len() == 1 {
        let command = &commands[0];
        let arguments: Vec<OsString> = command.arguments.iter().map(OsString::from).collect();
        return launch_named_tool(&command.binary, &arguments);
    }

    if !commands.iter().any(|command| requires_graphical_display(&command.binary)) {
        bail!("Multiple TTY-only tools need separate terminal sessions. Combine a GUI app with TTY tools, for example: slate firefox yazi.");
    }

    let has_display = env::var_os("DISPLAY").is_some() || env::var_os("WAYLAND_DISPLAY").is_some();
    if has_display {
        launch_multiple_with_display(&commands)
    } else {
        launch_graphical_from_tty(&commands)
    }
}

fn dispatch_external(args: &[OsString]) -> Result<()> {
    let Some(name) = args.first() else {
        bail!("Expected a binary name. Try slate tools.");
    };
    let name = name.to_str().context("Binary names must be valid UTF-8")?;

    let mut arguments = args[1..].to_vec();
    if name == "slate" {
        let Some(nested) = arguments.first() else {
            bail!("Use 'slate shell' or 'slate APP'; do not install a package named slate.");
        };
        let nested = nested.to_str().context("Command names must be valid UTF-8")?.to_string();
        arguments.remove(0);
        if nested == "shell" {
            return run_interactive(TuiScreen::Home);
        }
        if nested == "tools" {
            return tools_menu();
        }
        let mut words = vec![nested];
        words.extend(arguments.iter().map(|arg| {
            arg.to_str().map(str::to_string).unwrap_or_default()
        }));
        return launch_words(&words);
    }

    if name == "yazi" && arguments.first().is_some_and(|arg| arg == "--extras") {
        arguments.remove(0);
        let host = detect_host()?;
        let tool = find_tool("yazi")?.context("Yazi template is missing")?;
        let packages = packages_for_tool(&tool, &host, true)?;
        install_packages(&host, &packages, false)?;
        if !command_is_available("yazi") {
            bail!("Yazi was installed but its binary was not found in PATH");
        }
        return execute_binary("yazi", &arguments);
    }

    let mut words = vec![name.to_string()];
    words.extend(
        arguments
            .iter()
            .map(|arg| {
                arg.to_str()
                    .map(str::to_string)
                    .context("Application names and arguments must be valid UTF-8")
            })
            .collect::<Result<Vec<_>>>()?,
    );
    launch_words(&words)
}


fn release_tag_from_json(json: &str) -> Option<String> {
    let value = json.split_once("\"tag_name\"")?.1.split_once(':')?.1.trim_start();
    let value = value.strip_prefix('"')?;
    Some(value.split('"').next()?.to_string())
}

fn version_parts(version: &str) -> Option<[u64; 3]> {
    let version = version.trim().strip_prefix('v').unwrap_or(version.trim());
    let core = version.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let parsed = [
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    ];
    if parts.next().is_some() {
        return None;
    }
    Some(parsed)
}

fn version_is_newer(latest: &str, current: &str) -> bool {
    match (version_parts(latest), version_parts(current)) {
        (Some(latest), Some(current)) => latest > current,
        _ => false,
    }
}

fn check_for_update() -> Option<String> {
    const CACHE_TTL: u64 = 24 * 60 * 60;
    let cache_path = home_dir().ok()?.join(".cache/slate/update-check");
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();

    if let Ok(cached) = fs::read_to_string(&cache_path) {
        let mut lines = cached.lines();
        if let (Some(timestamp), Some(version)) = (lines.next(), lines.next()) {
            if timestamp.parse::<u64>().is_ok_and(|timestamp| now.saturating_sub(timestamp) < CACHE_TTL) {
                return version_is_newer(version, env!("CARGO_PKG_VERSION"))
                    .then(|| version.to_string());
            }
        }
    }

    if !command_exists("curl") {
        return None;
    }
    let output = Command::new("curl")
        .args([
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--connect-timeout",
            "1",
            "--max-time",
            "3",
            "--user-agent",
            "slate-script-update-check",
            "https://api.github.com/repos/flessan/slate-script/releases/latest",
        ])
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let json = String::from_utf8(output.stdout).ok()?;
    let latest = release_tag_from_json(&json)?;
    if let Some(parent) = cache_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(&cache_path, format!("{now}\n{latest}\n"));

    version_is_newer(&latest, env!("CARGO_PKG_VERSION")).then_some(latest)
}

fn open_url(url: &'static str) -> Result<()> {
    if (env::var_os("DISPLAY").is_some() || env::var_os("WAYLAND_DISPLAY").is_some())
        && command_exists("xdg-open")
    {
        Command::new("xdg-open")
            .arg(url)
            .spawn()
            .context("Could not open the URL with xdg-open")?;
    } else {
        println!("Open this URL in a browser: {url}");
    }
    Ok(())
}

fn print_about() -> Result<()> {
    println!("Slate Script v{}", env!("CARGO_PKG_VERSION"));
    println!("A lightweight, TTY-first Linux launcher and setup runner.");
    println!();
    println!("Website:  https://slate.dotfiles.qzz.io/");
    println!("Manual:   https://slate.dotfiles.qzz.io/docs/");
    println!("Source:   https://github.com/flessan/slate-script");
    println!("Support:  https://tako.id/fLeSs/gift");
    Ok(())
}

fn update_slate() -> Result<()> {
    let target = env::current_exe().context("Could not locate the running Slate executable")?;
    let target_text = target.to_str().context("The Slate executable path is not valid UTF-8")?;
    println!("Installed binary: {}", target.display());
    if !confirm("Download and install the latest verified Slate release?", false)? {
        bail!("Update cancelled");
    }

    let script_path = env::temp_dir().join(format!("slate-installer-{}.sh", std::process::id()));
    fs::write(&script_path, include_str!("../install.sh"))
        .with_context(|| format!("Could not prepare {}", script_path.display()))?;
    let result = Command::new("sh")
        .arg(&script_path)
        .arg("--update")
        .arg(target_text)
        .status()
        .context("Could not run the Slate updater");
    let _ = fs::remove_file(&script_path);
    let status = result?;
    if !status.success() {
        bail!("The update installer exited with status {status}");
    }
    println!("Slate was updated. Start a new process to use the new version.");
    Ok(())
}

fn strip_marked_block(contents: &str, start_marker: &str, end_marker: &str) -> Result<(String, bool)> {
    let start_count = contents.matches(start_marker).count();
    let end_count = contents.matches(end_marker).count();
    if start_count == 0 && end_count == 0 {
        return Ok((contents.to_string(), false));
    }
    if start_count != 1 || end_count != 1 {
        bail!("Multiple or incomplete Slate-managed shell blocks were found; leaving the file untouched");
    }
    let start = contents.find(start_marker).context("Missing block start marker")?;
    let end = contents.find(end_marker).context("Missing block end marker")?;
    if end < start {
        bail!("Invalid Slate-managed shell block; leaving the file untouched");
    }
    let mut after = end + end_marker.len();
    if contents.as_bytes().get(after) == Some(&b'\n') {
        after += 1;
    }
    let mut updated = String::with_capacity(contents.len());
    updated.push_str(&contents[..start]);
    updated.push_str(&contents[after..]);
    Ok((updated, true))
}

fn strip_installer_path_entries(contents: &str) -> (String, bool) {
    let mut lines = contents.lines().peekable();
    let mut kept = Vec::new();
    let mut changed = false;
    while let Some(line) = lines.next() {
        if line == "# Added by Slate Script installer" {
            let _ = lines.next();
            changed = true;
        } else {
            kept.push(line);
        }
    }
    let mut updated = kept.join("\n");
    if contents.ends_with('\n') && !updated.is_empty() {
        updated.push('\n');
    }
    (updated, changed)
}

fn remove_managed_shell_integration(home: &Path) -> Result<()> {
    for name in [".bashrc", ".zshrc", ".profile", ".bash_profile", ".zprofile"] {
        let path = home.join(name);
        let Ok(contents) = fs::read_to_string(&path) else {
            continue;
        };
        let (without_startup, startup_changed) =
            strip_marked_block(&contents, START_MARKER, END_MARKER)?;
        let (updated, path_changed) = strip_installer_path_entries(&without_startup);
        if startup_changed || path_changed {
            save_profile(&path, &updated)?;
            println!("Removed Slate shell integration from {}", path.display());
        }
    }

    let fish_path = home.join(".config/fish/conf.d/slate-path.fish");
    match fs::symlink_metadata(&fish_path) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            bail!("{} is a symbolic link; refusing to remove it", fish_path.display());
        }
        Ok(_) => {
            let contents = fs::read_to_string(&fish_path)
                .with_context(|| format!("Could not read {}", fish_path.display()))?;
            if contents.lines().all(|line| line.trim().is_empty() || line.starts_with("fish_add_path --global ")) {
                fs::remove_file(&fish_path)
                    .with_context(|| format!("Could not remove {}", fish_path.display()))?;
                println!("Removed Slate PATH configuration from {}", fish_path.display());
            } else {
                println!("Kept modified Fish configuration: {}", fish_path.display());
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error).with_context(|| format!("Could not inspect {}", fish_path.display())),
    }
    Ok(())
}

fn remove_installed_binary(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied && !is_root() && command_exists("sudo") => {
            let status = Command::new("sudo")
                .arg("rm")
                .arg("-f")
                .arg(path)
                .status()
                .context("Could not start sudo to remove Slate")?;
            if !status.success() {
                bail!("sudo rm exited with status {status}");
            }
            Ok(())
        }
        Err(error) => Err(error).with_context(|| format!("Could not remove {}", path.display())),
    }
}

fn uninstall_slate() -> Result<()> {
    let executable = env::current_exe().context("Could not locate the running Slate executable")?;
    println!("Slate executable: {}", executable.display());
    println!("Your .xinitrc, backups, and .slate profiles will be kept.");
    if !confirm("Remove Slate and its installer-managed shell entries?", false)? {
        bail!("Uninstall cancelled");
    }

    remove_managed_shell_integration(&home_dir()?)?;
    let cache = home_dir()?.join(".cache/slate");
    let _ = fs::remove_file(cache.join("update-check"));
    let _ = fs::remove_dir(&cache);
    remove_installed_binary(&executable)?;
    println!("Slate was uninstalled.");
    Ok(())
}

fn doctor() -> Result<()> {
    let host = detect_host()?;
    print_host(&host);
    println!();
    print_check("interactive TTY", io::stdin().is_terminal());
    print_check("sudo available", is_root() || command_exists("sudo"));
    print_check("startx available", command_exists("startx"));
    print_check("Yazi available", command_exists("yazi"));
    print_check("btop available", command_exists("btop"));
    print_check("fastfetch available", command_exists("fastfetch"));
    print_check("fzf available", command_exists("fzf"));
    print_check("~/.xinitrc", home_dir()?.join(".xinitrc").is_file());
    Ok(())
}

fn print_check(label: &str, passed: bool) {
    println!("{:>3}  {}", if passed { "OK" } else { "--" }, label);
}

fn is_arch_family() -> bool {
    let Ok(contents) = fs::read_to_string("/etc/os-release") else {
        return false;
    };

    let mut id = String::new();
    let mut id_like = String::new();
    for line in contents.lines() {
        if let Some(value) = line.strip_prefix("ID=") {
            id = value.trim_matches('"').to_ascii_lowercase();
        } else if let Some(value) = line.strip_prefix("ID_LIKE=") {
            id_like = value.trim_matches('"').to_ascii_lowercase();
        }
    }

    id == "arch" || id == "cachyos" || id_like.split_whitespace().any(|item| item == "arch")
}

fn command_exists(command: &str) -> bool {
    env::var_os("PATH")
        .map(|paths| env::split_paths(&paths).any(|path| path.join(command).is_file()))
        .unwrap_or(false)
}

fn update_startup(enable: bool, tty: &str) -> Result<()> {
    if enable
        && (tty.is_empty() || tty.chars().any(char::is_control) || !tty.starts_with("/dev/tty"))
    {
        bail!("The TTY must be an absolute device path such as /dev/tty1");
    }

    let shell = env::var("SHELL").unwrap_or_else(|_| "/bin/bash".to_string());
    let shell_name = Path::new(&shell)
        .file_name()
        .and_then(OsStr::to_str)
        .unwrap_or("bash");

    let profile_name = match shell_name {
        "bash" => ".bash_profile",
        "zsh" => ".zprofile",
        other => bail!("Automatic startup currently supports bash and zsh, not {other}"),
    };

    let path = home_dir()?.join(profile_name);
    let existing = fs::read_to_string(&path).unwrap_or_default();

    if enable {
        if existing.contains(START_MARKER) || existing.contains(END_MARKER) {
            bail!(
                "A Slate startup block already exists or is incomplete in {}",
                path.display()
            );
        }

        let block = format!(
            "{START_MARKER}\nif [ -z \"$DISPLAY\" ] && [ \"$(tty 2>/dev/null)\" = {} ] && command -v slate >/dev/null 2>&1; then\n    exec slate\nfi\n{END_MARKER}\n",
            shell_quote(tty)
        );
        let mut updated = existing;
        if !updated.is_empty() && !updated.ends_with('\n') {
            updated.push('\n');
        }
        if !updated.is_empty() {
            updated.push('\n');
        }
        updated.push_str(&block);
        save_profile(&path, &updated)?;
        println!(
            "Slate will start after login on {tty}. File updated: {}",
            path.display()
        );
        println!("Log in normally; this does not enable automatic login.");
    } else {
        let start = existing.find(START_MARKER);
        let end = existing.find(END_MARKER);
        match (start, end) {
            (None, None) => {
                println!("No Slate startup block found in {}", path.display());
                return Ok(());
            }
            (Some(_), None) | (None, Some(_)) => {
                bail!(
                    "Incomplete Slate startup block in {}; edit it manually",
                    path.display()
                );
            }
            (Some(_), Some(end))
                if existing[end..].contains(END_MARKER)
                    && existing[end + END_MARKER.len()..].contains(END_MARKER) =>
            {
                bail!(
                    "Multiple Slate startup blocks found in {}; edit them manually",
                    path.display()
                );
            }
            (Some(start), Some(end)) if end < start => {
                bail!(
                    "Invalid Slate startup block in {}; edit it manually",
                    path.display()
                );
            }
            (Some(start), Some(end)) => {
                let end = existing[end..]
                    .find('\n')
                    .map(|offset| end + offset + 1)
                    .unwrap_or(existing.len());
                let mut updated = String::with_capacity(existing.len());
                updated.push_str(&existing[..start]);
                updated.push_str(&existing[end..]);
                save_profile(&path, &updated)?;
                println!("Slate startup removed from {}", path.display());
            }
        }
    }

    Ok(())
}

fn save_profile(path: &Path, contents: &str) -> Result<()> {
    if fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
        bail!(
            "{} is a symbolic link; refusing to replace it",
            path.display()
        );
    }
    if path.exists() {
        backup_file(path)?;
    }
    let mode = file_mode(path).unwrap_or(0o644);
    atomic_write(path, contents.as_bytes(), mode)
}

fn file_mode(path: &Path) -> Option<u32> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path)
            .ok()
            .map(|metadata| metadata.permissions().mode() & 0o777)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}

fn backup_file(path: &Path) -> Result<PathBuf> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .and_then(OsStr::to_str)
        .unwrap_or("slate-config");
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    for suffix in 0..1000_u32 {
        let extra = if suffix == 0 {
            String::new()
        } else {
            format!("-{suffix}")
        };
        let backup = parent.join(format!("{name}.slate-backup-{timestamp}{extra}"));
        if !backup.exists() {
            fs::copy(path, &backup)
                .with_context(|| format!("Could not back up {}", path.display()))?;
            return Ok(backup);
        }
    }
    bail!("Could not choose a unique backup filename")
}

fn atomic_write(path: &Path, contents: &[u8], mode: u32) -> Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).with_context(|| format!("Could not create {}", parent.display()))?;

    let filename = path
        .file_name()
        .and_then(OsStr::to_str)
        .unwrap_or("slate-config");
    let temporary = parent.join(format!(".{filename}.slate-tmp-{}", std::process::id()));

    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(mode);
    }

    let write_result = (|| -> Result<()> {
        let mut file = options
            .open(&temporary)
            .with_context(|| format!("Could not create {}", temporary.display()))?;
        file.write_all(contents)?;
        file.sync_all()?;
        fs::rename(&temporary, path)
            .with_context(|| format!("Could not replace {}", path.display()))?;
        Ok(())
    })();

    if write_result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    let _ = mode;
    write_result
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn home_dir() -> Result<PathBuf> {
    env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .context("HOME is not set to an absolute path")
}


#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TuiScreen {
    Home,
    Tools,
    About,
    Input(InputMode),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InputMode {
    Launch,
    Install,
}

#[derive(Debug)]
enum TuiAction {
    Exit,
    Launch(String),
    Install(String),
    Doctor,
    Update,
    Uninstall,
    OpenUrl(&'static str),
}

struct TuiApp {
    screen: TuiScreen,
    home_selection: usize,
    tool_selection: usize,
    input: String,
    tools: Vec<ToolTemplate>,
    host: HostInfo,
    update_available: Option<String>,
}

struct TerminalCleanup;

impl Drop for TerminalCleanup {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen, Show);
    }
}

fn tools_menu() -> Result<()> {
    run_interactive(TuiScreen::Tools)
}

fn run_interactive(start_screen: TuiScreen) -> Result<()> {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        bail!("Slate's interactive menu needs a real terminal. Use slate --help for commands.");
    }

    let host = detect_host()?;
    let tools = load_tool_catalog()?.tools;
    let update_available = check_for_update();
    let mut app = TuiApp {
        screen: start_screen,
        home_selection: 0,
        tool_selection: 0,
        input: String::new(),
        tools,
        host,
        update_available,
    };

    let action = {
        enable_raw_mode().context("Could not enable terminal input mode")?;
        let mut stdout = io::stdout();
        if let Err(error) = execute!(stdout, EnterAlternateScreen, Hide) {
            let _ = disable_raw_mode();
            return Err(error).context("Could not enter the Slate interface");
        }

        let _cleanup = TerminalCleanup;
        let backend = CrosstermBackend::new(stdout);
        let mut terminal = Terminal::new(backend)?;
        terminal.clear()?;

        loop {
            terminal.draw(|frame| render_tui(frame, &app))?;

            if event::poll(Duration::from_millis(250))? {
                if let Event::Key(key) = event::read()? {
                    if let Some(action) = handle_tui_key(key, &mut app) {
                        break action;
                    }
                }
            }
        }
    };

    match action {
        TuiAction::Exit => Ok(()),
        TuiAction::Launch(input) => launch_from_input(&input),
        TuiAction::Install(package) => install_named_package(&package, false, false),
        TuiAction::Doctor => doctor(),
        TuiAction::Update => update_slate(),
        TuiAction::Uninstall => uninstall_slate(),
        TuiAction::OpenUrl(url) => open_url(url),
    }
}

fn handle_tui_key(key: KeyEvent, app: &mut TuiApp) -> Option<TuiAction> {
    if key.kind == KeyEventKind::Release {
        return None;
    }

    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
        return Some(TuiAction::Exit);
    }

    match app.screen {
        TuiScreen::Home => match key.code {
            KeyCode::Up | KeyCode::Char('k') => {
                app.home_selection = if app.home_selection == 0 { 7 } else { app.home_selection - 1 };
            }
            KeyCode::Down | KeyCode::Char('j') => {
                app.home_selection = (app.home_selection + 1) % 8;
            }
            KeyCode::Char('1') => app.home_selection = 0,
            KeyCode::Char('2') => app.home_selection = 1,
            KeyCode::Char('3') => app.home_selection = 2,
            KeyCode::Char('4') => app.home_selection = 3,
            KeyCode::Char('5') => app.home_selection = 4,
            KeyCode::Char('6') => app.home_selection = 5,
            KeyCode::Char('7') => app.home_selection = 6,
            KeyCode::Char('8') => app.home_selection = 7,
            KeyCode::Enter => return activate_home_item(app),
            KeyCode::Char('q') | KeyCode::Esc => return Some(TuiAction::Exit),
            _ => {}
        },
        TuiScreen::Tools => match key.code {
            KeyCode::Up | KeyCode::Char('k') => {
                app.tool_selection = if app.tool_selection == 0 {
                    app.tools.len().saturating_sub(1)
                } else {
                    app.tool_selection - 1
                };
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if !app.tools.is_empty() {
                    app.tool_selection = (app.tool_selection + 1) % app.tools.len();
                }
            }
            KeyCode::Enter => {
                if let Some(tool) = app.tools.get(app.tool_selection) {
                    return Some(TuiAction::Launch(tool.binary.clone()));
                }
            }
            KeyCode::Esc | KeyCode::Char('q') => app.screen = TuiScreen::Home,
            _ => {}
        },
        TuiScreen::About => match key.code {
            KeyCode::Char('o') => return Some(TuiAction::OpenUrl("https://github.com/flessan/slate-script")),
            KeyCode::Char('d') => return Some(TuiAction::OpenUrl("https://tako.id/fLeSs/gift")),
            KeyCode::Esc | KeyCode::Char('q') => app.screen = TuiScreen::Home,
            _ => {}
        },
        TuiScreen::Input(mode) => match key.code {
            KeyCode::Esc => {
                app.screen = TuiScreen::Home;
                app.input.clear();
            }
            KeyCode::Enter if !app.input.trim().is_empty() => {
                let value = app.input.trim().to_string();
                return Some(match mode {
                    InputMode::Launch => TuiAction::Launch(value),
                    InputMode::Install => TuiAction::Install(value),
                });
            }
            KeyCode::Backspace => {
                app.input.pop();
            }
            KeyCode::Char(character)
                if !key.modifiers.contains(KeyModifiers::CONTROL)
                    && !key.modifiers.contains(KeyModifiers::ALT) =>
            {
                app.input.push(character);
            }
            _ => {}
        },
    }

    None
}

fn activate_home_item(app: &mut TuiApp) -> Option<TuiAction> {
    match app.home_selection {
        0 => {
            app.input.clear();
            app.screen = TuiScreen::Input(InputMode::Launch);
            None
        }
        1 => {
            app.screen = TuiScreen::Tools;
            app.tool_selection = 0;
            None
        }
        2 => {
            app.input.clear();
            app.screen = TuiScreen::Input(InputMode::Install);
            None
        }
        3 => Some(TuiAction::Doctor),
        4 => Some(TuiAction::Update),
        5 => {
            app.screen = TuiScreen::About;
            None
        }
        6 => Some(TuiAction::Uninstall),
        _ => Some(TuiAction::Exit),
    }
}

fn render_tui(frame: &mut Frame<'_>, app: &TuiApp) {
    let area = frame.area();
    frame.render_widget(
        Block::default().style(Style::default().bg(Color::Rgb(20, 25, 32))),
        area,
    );

    let root = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(4),
            Constraint::Min(8),
            Constraint::Length(2),
        ])
        .split(area);

    let header = Paragraph::new(vec![
        Line::from(vec![
            Span::styled(
                " SLATE ",
                Style::default()
                    .fg(Color::Rgb(20, 25, 32))
                    .bg(Color::Rgb(145, 205, 220))
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                "  LINUX TOOLKIT",
                Style::default()
                    .fg(Color::Rgb(229, 235, 240))
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(Span::styled(
            "  Launch, install, and manage your tools without the busywork.",
            Style::default().fg(Color::Rgb(155, 169, 182)),
        )),
    ])
    .block(
        Block::default()
            .borders(Borders::BOTTOM)
            .border_style(Style::default().fg(Color::Rgb(65, 78, 91))),
    );
    frame.render_widget(header, root[0]);

    match app.screen {
        TuiScreen::Home => render_home(frame, root[1], app),
        TuiScreen::Tools => render_tools(frame, root[1], app),
        TuiScreen::About => render_about(frame, root[1]),
        TuiScreen::Input(mode) => render_input(frame, root[1], app, mode),
    }

    let footer = Paragraph::new(Line::from(vec![
        Span::styled(" ↑/↓ ", Style::default().fg(Color::Rgb(145, 205, 220)).add_modifier(Modifier::BOLD)),
        Span::raw("Navigate   "),
        Span::styled("Enter", Style::default().fg(Color::Rgb(145, 205, 220)).add_modifier(Modifier::BOLD)),
        Span::raw(" Select   "),
        Span::styled("Esc", Style::default().fg(Color::Rgb(145, 205, 220)).add_modifier(Modifier::BOLD)),
        Span::raw(" Back   "),
        Span::styled("q", Style::default().fg(Color::Rgb(145, 205, 220)).add_modifier(Modifier::BOLD)),
        Span::raw(" Exit"),
    ]))
    .alignment(Alignment::Center)
    .style(Style::default().fg(Color::Rgb(155, 169, 182)));
    frame.render_widget(footer, root[2]);
}

fn render_home(frame: &mut Frame<'_>, area: Rect, app: &TuiApp) {
    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(56), Constraint::Percentage(44)])
        .split(area);

    let menu = [
        ("Launch a command", "Run an application or terminal tool"),
        ("Browse tool templates", "Choose from Slate's built-in tools"),
        ("Install a package", "Use your detected system package manager"),
        ("System diagnostics", "Check your system and available tools"),
        ("Update Slate", "Download the latest verified release"),
        ("About & support", "Project details, source, and donation link"),
        ("Uninstall Slate", "Remove Slate and its managed shell entries"),
        ("Exit Slate", "Return to your terminal"),
    ];

    let items: Vec<ListItem<'_>> = menu
        .iter()
        .enumerate()
        .map(|(index, (title, description))| {
            ListItem::new(vec![
                Line::from(vec![
                    Span::styled(
                        format!(" {} ", index + 1),
                        Style::default().fg(Color::Rgb(145, 205, 220)).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(*title, Style::default().fg(Color::Rgb(229, 235, 240)).add_modifier(Modifier::BOLD)),
                ]),
                Line::from(Span::styled(
                    format!("   {description}"),
                    Style::default().fg(Color::Rgb(145, 158, 171)),
                )),
            ])
        })
        .collect();

    let list = List::new(items)
        .block(
            Block::default()
                .title("  GET STARTED  ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::Rgb(65, 78, 91))),
        )
        .highlight_symbol("▸ ")
        .highlight_style(
            Style::default()
                .bg(Color::Rgb(42, 56, 68))
                .fg(Color::Rgb(255, 224, 140))
                .add_modifier(Modifier::BOLD),
        );

    let mut state = ListState::default();
    state.select(Some(app.home_selection));
    frame.render_stateful_widget(list, columns[0], &mut state);

    let right = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(8), Constraint::Min(5)])
        .split(columns[1]);

    let manager = app
        .host
        .package_manager
        .map(|package_manager| package_manager.id)
        .unwrap_or("not detected");
    let update_line = if let Some(version) = &app.update_available {
        Line::from(Span::styled(
            format!("Update available: {version} · run slate update"),
            Style::default().fg(Color::Rgb(255, 205, 115)).add_modifier(Modifier::BOLD),
        ))
    } else {
        Line::from(format!("Slate version {}", env!("CARGO_PKG_VERSION")))
    };
    let system = Paragraph::new(vec![
        Line::from(Span::styled(
            app.host.distro_name.as_str(),
            Style::default().fg(Color::Rgb(229, 235, 240)).add_modifier(Modifier::BOLD),
        )),
        Line::from(format!("Architecture   {}", app.host.architecture)),
        Line::from(format!("Package manager {manager}")),
        update_line,
        Line::from(Span::styled(
            "Applications run as your regular user.",
            Style::default().fg(Color::Rgb(145, 158, 171)),
        )),
    ])
    .block(
        Block::default()
            .title("  THIS MACHINE  ")
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::Rgb(65, 78, 91))),
    )
    .wrap(Wrap { trim: true });
    frame.render_widget(system, right[0]);

    let mut tool_lines = vec![Line::from(Span::styled(
        "Included tool templates",
        Style::default().fg(Color::Rgb(229, 235, 240)).add_modifier(Modifier::BOLD),
    ))];
    for tool in &app.tools {
        let state = if command_is_available(&tool.binary) {
            Span::styled("ready", Style::default().fg(Color::Rgb(147, 205, 150)))
        } else {
            Span::styled("install on launch", Style::default().fg(Color::Rgb(220, 190, 125)))
        };
        tool_lines.push(Line::from(vec![
            Span::styled(format!("  {:<10}", tool.name), Style::default().fg(Color::Rgb(190, 205, 217))),
            state,
        ]));
    }
    let templates = Paragraph::new(tool_lines)
        .block(
            Block::default()
                .title("  TOOLBOX  ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::Rgb(65, 78, 91))),
        )
        .wrap(Wrap { trim: true });
    frame.render_widget(templates, right[1]);
}

fn render_about(frame: &mut Frame<'_>, area: Rect) {
    let lines = vec![
        Line::from(Span::styled(
            format!("Slate Script v{}", env!("CARGO_PKG_VERSION")),
            Style::default().fg(Color::Rgb(229, 235, 240)).add_modifier(Modifier::BOLD),
        )),
        Line::from("A lightweight, TTY-first Linux launcher and setup runner."),
        Line::from(""),
        Line::from(Span::styled("PROJECT", Style::default().fg(Color::Rgb(145, 205, 220)).add_modifier(Modifier::BOLD))),
        Line::from("https://slate.dotfiles.qzz.io/"),
        Line::from("https://slate.dotfiles.qzz.io/docs/"),
        Line::from("https://github.com/flessan/slate-script"),
        Line::from(""),
        Line::from(Span::styled("SUPPORT THE DEVELOPER", Style::default().fg(Color::Rgb(145, 205, 220)).add_modifier(Modifier::BOLD))),
        Line::from("https://tako.id/fLeSs/gift"),
        Line::from(""),
        Line::from("Press o to open the source code, d to donate, or Esc to return."),
    ];
    let panel = Paragraph::new(lines)
        .block(
            Block::default()
                .title("  ABOUT SLATE  ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::Rgb(65, 78, 91))),
        )
        .wrap(Wrap { trim: true });
    frame.render_widget(panel, area);
}

fn render_tools(frame: &mut Frame<'_>, area: Rect, app: &TuiApp) {
    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(60), Constraint::Percentage(40)])
        .split(area);

    let items: Vec<ListItem<'_>> = app
        .tools
        .iter()
        .map(|tool| {
            let state = if command_is_available(&tool.binary) {
                "INSTALLED"
            } else {
                "INSTALL WHEN SELECTED"
            };
            ListItem::new(vec![
                Line::from(Span::styled(
                    tool.name.clone(),
                    Style::default().fg(Color::Rgb(229, 235, 240)).add_modifier(Modifier::BOLD),
                )),
                Line::from(Span::styled(
                    format!("  {}  [{state}]", tool.description),
                    Style::default().fg(Color::Rgb(145, 158, 171)),
                )),
            ])
        })
        .collect();

    let list = List::new(items)
        .block(
            Block::default()
                .title("  AVAILABLE TOOLS  ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::Rgb(65, 78, 91))),
        )
        .highlight_symbol("▸ ")
        .highlight_style(
            Style::default()
                .bg(Color::Rgb(42, 56, 68))
                .fg(Color::Rgb(255, 224, 140))
                .add_modifier(Modifier::BOLD),
        );

    let mut state = ListState::default();
    if !app.tools.is_empty() {
        state.select(Some(app.tool_selection.min(app.tools.len() - 1)));
    }
    frame.render_stateful_widget(list, columns[0], &mut state);

    let selected = app.tools.get(app.tool_selection);
    let details = if let Some(tool) = selected {
        vec![
            Line::from(Span::styled(
                tool.name.as_str(),
                Style::default().fg(Color::Rgb(229, 235, 240)).add_modifier(Modifier::BOLD),
            )),
            Line::from(""),
            Line::from(tool.description.as_str()),
            Line::from(""),
            Line::from(Span::styled(
                format!("Binary: {}", tool.binary),
                Style::default().fg(Color::Rgb(155, 169, 182)),
            )),
            Line::from(Span::styled(
                format!("Packages: {}", tool.packages.join(", ")),
                Style::default().fg(Color::Rgb(155, 169, 182)),
            )),
            Line::from(""),
            Line::from("Press Enter to launch."),
        ]
    } else {
        vec![Line::from("No tool templates found.")]
    };

    let panel = Paragraph::new(details)
        .block(
            Block::default()
                .title("  TOOL DETAILS  ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::Rgb(65, 78, 91))),
        )
        .wrap(Wrap { trim: true });
    frame.render_widget(panel, columns[1]);
}

fn render_input(frame: &mut Frame<'_>, area: Rect, app: &TuiApp, mode: InputMode) {
    let popup = centered_rect(74, 44, area);
    let title = match mode {
        InputMode::Launch => "  LAUNCH A COMMAND  ",
        InputMode::Install => "  INSTALL A PACKAGE  ",
    };
    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Rgb(145, 205, 220)));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);

    let description = match mode {
        InputMode::Launch => "Enter an application name, optionally followed by arguments.",
        InputMode::Install => "Enter the package name you want to install.",
    };
    let example = match mode {
        InputMode::Launch => "Example: firefox  |  yazi ~/Downloads  |  nvim README.md",
        InputMode::Install => "Example: ripgrep  |  ffmpeg  |  yazi",
    };
    let shown_input = if app.input.is_empty() {
        "Type here..."
    } else {
        app.input.as_str()
    };
    let input_color = if app.input.is_empty() {
        Color::Rgb(116, 130, 143)
    } else {
        Color::Rgb(255, 224, 140)
    };
    let lines = vec![
        Line::from(Span::styled(description, Style::default().fg(Color::Rgb(190, 205, 217)))),
        Line::from(""),
        Line::from(vec![
            Span::styled(" > ", Style::default().fg(Color::Rgb(145, 205, 220)).add_modifier(Modifier::BOLD)),
            Span::styled(shown_input, Style::default().fg(input_color).add_modifier(Modifier::BOLD)),
            Span::styled("▌", Style::default().fg(Color::Rgb(145, 205, 220))),
        ]),
        Line::from(""),
        Line::from(Span::styled(example, Style::default().fg(Color::Rgb(116, 130, 143)))),
        Line::from("Press Enter to continue, Esc to go back."),
    ];
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), inner);
}

fn centered_rect(percent_x: u16, percent_y: u16, area: Rect) -> Rect {
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(area);
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(vertical[1])[1]
}

fn launch_from_input(input: &str) -> Result<()> {
    let mut words = shell_words::split(input).context("Could not parse the launch command")?;
    if words.first().is_some_and(|word| word == "slate") {
        words.remove(0);
    }
    if words.first().is_some_and(|word| word == "shell") && words.len() == 1 {
        return run_interactive(TuiScreen::Home);
    }
    launch_words(&words)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_firefox_example() {
        let profile = read_profile_from_str(include_str!("../examples/firefox.slate")).unwrap();
        assert_eq!(profile.name, "firefox");
        assert_eq!(profile.session.command, vec!["firefox"]);
    }

    #[test]
    fn renders_a_minimal_xinitrc() {
        let profile = read_profile_from_str(include_str!("../examples/firefox.slate")).unwrap();
        let rendered = render_xinitrc(&profile);
        assert!(rendered.starts_with("#!/bin/sh\n# Generated by Slate Script."));
        assert!(rendered.contains("/etc/X11/xinit/xinitrc.d"));
        assert!(rendered.contains("'openbox-session' &"));
        assert!(rendered.ends_with("exec 'firefox'\n"));
    }

    #[test]
    fn recognizes_common_graphical_applications() {
        assert!(requires_graphical_display("firefox"));
        assert!(requires_graphical_display("/usr/bin/chromium"));
        assert!(requires_graphical_display("code"));
        assert!(!requires_graphical_display("btop"));
        assert!(!requires_graphical_display("yazi"));
    }

    #[test]
    fn maps_supported_graphical_apps_to_arch_packages() {
        assert_eq!(graphical_app_package("firefox"), Some("firefox"));
        assert_eq!(graphical_app_package("chromium"), Some("chromium"));
        assert_eq!(graphical_app_package("thunderbird"), Some("thunderbird"));
        assert_eq!(graphical_app_package("code"), None);
    }

    #[test]
    fn minimal_gui_session_includes_xorg_and_openbox() {
        let host = HostInfo {
            distro_id: "cachyos".to_string(),
            distro_name: "CachyOS".to_string(),
            architecture: "x86_64".to_string(),
            package_manager: Some(PackageManager {
                id: "pacman",
                executable: "pacman",
            }),
        };
        let command = LaunchCommand {
            binary: "firefox".to_string(),
            arguments: Vec::new(),
        };
        let (packages, needs_terminal) =
            graphical_session_packages(&[command], &host).unwrap();
        assert!(!needs_terminal);
        assert!(packages.contains(&"xorg-server".to_string()));
        assert!(packages.contains(&"xorg-xinit".to_string()));
        assert!(packages.contains(&"openbox".to_string()));
        assert!(packages.contains(&"mesa".to_string()));
        if !command_is_available("firefox") {
            assert!(packages.contains(&"firefox".to_string()));
        }
        assert!(!packages.contains(&"xterm".to_string()));
    }

    #[test]
    fn mixed_gui_and_tty_session_includes_xterm_and_tool_packages() {
        let host = HostInfo {
            distro_id: "cachyos".to_string(),
            distro_name: "CachyOS".to_string(),
            architecture: "x86_64".to_string(),
            package_manager: Some(PackageManager {
                id: "pacman",
                executable: "pacman",
            }),
        };
        let commands = vec![
            LaunchCommand {
                binary: "firefox".to_string(),
                arguments: Vec::new(),
            },
            LaunchCommand {
                binary: "yazi".to_string(),
                arguments: Vec::new(),
            },
        ];
        let (packages, needs_terminal) =
            graphical_session_packages(&commands, &host).unwrap();
        assert!(needs_terminal);
        assert!(packages.contains(&"xterm".to_string()));
        assert!(packages.contains(&"yazi".to_string()));
        assert!(packages.contains(&"file".to_string()));
    }

    #[test]
    fn multi_app_session_waits_for_every_application() {
        let commands = vec![
            LaunchCommand {
                binary: "firefox".to_string(),
                arguments: Vec::new(),
            },
            LaunchCommand {
                binary: "yazi".to_string(),
                arguments: vec!["~/Downloads".to_string()],
            },
        ];
        let rendered = render_multi_app_xinitrc(&commands).unwrap();
        assert!(rendered.contains("'firefox' &"));
        assert!(rendered.contains("'xterm' '-e' 'yazi' '~/Downloads' &"));
        assert!(rendered.contains("for app_pid in $app_pids"));
        assert!(rendered.contains(r#"wait "$app_pid""#));
        assert!(rendered.contains(r#"kill "$wm_pid""#));
    }

    #[test]
    fn launch_parser_splits_known_tools_into_separate_windows() {
        let words = vec![
            "firefox".to_string(),
            "yazi".to_string(),
            "~/Downloads".to_string(),
        ];
        let commands = parse_launch_commands(&words).unwrap();
        assert_eq!(commands.len(), 2);
        assert_eq!(commands[0].binary, "firefox");
        assert_eq!(commands[1].binary, "yazi");
        assert_eq!(commands[1].arguments, vec!["~/Downloads"]);
    }

    #[test]
    fn launch_parser_keeps_urls_as_application_arguments() {
        let words = vec![
            "firefox".to_string(),
            "https://example.com".to_string(),
        ];
        let commands = parse_launch_commands(&words).unwrap();
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0].arguments, vec!["https://example.com"]);
    }

    #[test]
    fn launch_input_accepts_a_command_with_arguments() {
        let commands = parse_launch_commands(&["nvim".to_string(), "README.md".to_string()]).unwrap();
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0].binary, "nvim");
        assert_eq!(commands[0].arguments, vec!["README.md"]);
    }

    #[test]
    fn launch_input_recovers_from_a_repeated_slate_prefix() {
        let commands = parse_launch_commands(&["slate".to_string(), "firefox".to_string()]).unwrap();
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0].binary, "firefox");
        assert!(commands[0].arguments.is_empty());
    }

    #[test]
    fn shell_arguments_are_quoted() {
        assert_eq!(shell_quote("it's fine"), "'it'\\''s fine'");
    }

    #[test]
    fn rejects_unsupported_session_backends() {
        let source = include_str!("../examples/firefox.slate")
            .replace("backend = \"x11\"", "backend = \"wayland\"");
        let profile: SlateFile = toml::from_str(&source).unwrap();
        assert!(validate_profile(&profile).is_err());
    }

    #[test]
    fn loads_the_small_tty_tool_catalog() {
        let catalog = load_tool_catalog().unwrap();
        assert_eq!(catalog.version, 1);
        assert!(catalog.tools.iter().any(|tool| {
            tool.name == "yazi"
                && tool.binary == "yazi"
                && tool.packages.contains(&"file".to_string())
        }));
    }

    #[test]
    fn pacman_install_plan_is_non_interactive_until_confirmed_by_slate() {
        let manager = PackageManager {
            id: "pacman",
            executable: "pacman",
        };
        let args = package_manager_args(manager, &["yazi".to_string(), "file".to_string()]);
        assert_eq!(args, vec!["-S", "--needed", "--noconfirm", "yazi", "file"]);
    }

    #[test]
    fn parses_latest_release_tag() {
        assert_eq!(
            release_tag_from_json(r#"{"tag_name":"v0.1.1","name":"Release"}"#),
            Some("v0.1.1".to_string())
        );
    }

    #[test]
    fn compares_release_versions_numerically() {
        assert!(version_is_newer("v0.10.0", "0.9.9"));
        assert!(version_is_newer("0.1.2", "0.1.1"));
        assert!(!version_is_newer("v0.1.1", "0.1.1"));
        assert!(!version_is_newer("v0.1.0", "0.1.1"));
    }

    #[test]
    fn removes_only_the_marked_startup_block() {
        let source = "before\n# >>> slate-script >>>\nexec slate\n# <<< slate-script <<<\nafter\n";
        let (updated, changed) = strip_marked_block(source, START_MARKER, END_MARKER).unwrap();
        assert!(changed);
        assert_eq!(updated, "before\nafter\n");
    }

    #[test]
    fn removes_only_the_installer_path_entry() {
        let source = "keep-this\n# Added by Slate Script installer\nexport PATH=\"/usr/local/bin:$PATH\"\nkeep-that\n";
        let (updated, changed) = strip_installer_path_entries(source);
        assert!(changed);
        assert_eq!(updated, "keep-this\nkeep-that\n");
    }
}
