use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use rustyline::{error::ReadlineError, DefaultEditor};
use serde::Deserialize;
use std::{
    env,
    ffi::OsStr,
    fs::{self, OpenOptions},
    io::{self, IsTerminal, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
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
    /// Start or stop Slate after logging in on tty1.
    Startup {
        #[command(subcommand)]
        action: StartupAction,
    },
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
        Some(Commands::Startup { action }) => match action {
            StartupAction::Enable { tty } => update_startup(true, &tty),
            StartupAction::Disable => update_startup(false, "/dev/tty1"),
        },
        None => repl(),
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
        "#!/bin/sh\n# Generated by Slate Script. Edit the .slate source instead.\n{} &\nexec {}\n",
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

fn run_profile(path: &Path) -> Result<()> {
    let profile = read_profile(path)?;
    if !io::stdin().is_terminal() {
        bail!("A real TTY is required to start Xorg");
    }
    if env::var_os("DISPLAY").is_some() {
        bail!("An X display is already active; run Slate from a text console instead");
    }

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

    if !command_exists("startx") {
        bail!("startx was not found; run slate setup {}", path.display());
    }

    println!(
        "Starting {}. Return to the console after closing the session.",
        profile.name
    );
    let status = Command::new("startx")
        .status()
        .context("Could not start startx")?;

    if !status.success() {
        bail!("startx exited with status {status}");
    }
    Ok(())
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

fn doctor() -> Result<()> {
    let arch = is_arch_family();
    let pacman = command_exists("pacman");
    let startx = command_exists("startx");
    let sudo = command_exists("sudo");
    let tty = io::stdin().is_terminal();

    print_check("Arch-based Linux", arch);
    print_check("pacman", pacman);
    print_check("sudo", sudo);
    print_check("startx", startx);
    print_check("interactive TTY", tty);

    let xinitrc = home_dir()?.join(".xinitrc");
    print_check("~/.xinitrc", xinitrc.is_file());

    if !arch || !pacman || !sudo {
        println!("Some setup requirements are missing. Slate setup currently targets Arch-based systems.");
    }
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

fn repl() -> Result<()> {
    let mut editor = DefaultEditor::new().context("Could not initialize terminal input")?;
    let user = env::var("USER").unwrap_or_else(|_| "user".to_string());
    let host = fs::read_to_string("/etc/hostname")
        .unwrap_or_else(|_| "linux\n".to_string())
        .trim()
        .to_string();

    println!("Slate Script {}", env!("CARGO_PKG_VERSION"));
    println!("Type :help for Slate commands. Linux commands run through your login shell.");
    println!();

    loop {
        let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("?"));
        let prompt = format!("{user}@{host} {} $ ", display_path(&cwd));
        let line = match editor.readline(&prompt) {
            Ok(line) => line,
            Err(ReadlineError::Interrupted) => {
                println!("^C");
                continue;
            }
            Err(ReadlineError::Eof) => break,
            Err(error) => return Err(error).context("Terminal input failed"),
        };

        if line.trim().is_empty() {
            continue;
        }
        let _ = editor.add_history_entry(line.as_str());

        let words = shell_words::split(&line).context("Could not parse command")?;
        if words.is_empty() {
            continue;
        }

        if matches!(words[0].as_str(), ":exit" | "exit" | "logout") {
            break;
        }

        let result = (|| -> Result<()> {
            match words[0].as_str() {
                ":help" => print_help(),
                ":doctor" => doctor()?,
                ":setup" => {
                    let file = required_argument(&words, ":setup <file.slate>")?;
                    setup_profile(Path::new(file), false)?;
                }
                ":run" => {
                    let file = required_argument(&words, ":run <file.slate>")?;
                    run_profile(Path::new(file))?;
                }
                ":startup" => match words.get(1).map(String::as_str) {
                    Some("enable") => update_startup(true, "/dev/tty1")?,
                    Some("disable") => update_startup(false, "/dev/tty1")?,
                    _ => println!("Usage: :startup enable|disable"),
                },
                "cd" => change_directory(&words)?,
                _ => run_system_command(&line)?,
            }
            Ok(())
        })();

        if let Err(error) = result {
            eprintln!("slate: {error:#}");
        }
    }
    Ok(())
}

fn required_argument<'a>(words: &'a [String], usage: &str) -> Result<&'a str> {
    if words.len() != 2 {
        bail!("Usage: {usage}");
    }
    Ok(&words[1])
}

fn change_directory(words: &[String]) -> Result<()> {
    if words.len() > 2 {
        bail!("Usage: cd [directory]");
    }

    let home = home_dir()?;
    let target = match words.get(1).map(String::as_str) {
        None | Some("~") => home,
        Some(value) if value.starts_with("~/") => home.join(&value[2..]),
        Some(value) => PathBuf::from(value),
    };

    env::set_current_dir(&target)
        .with_context(|| format!("Could not change directory to {}", target.display()))
}

fn run_system_command(line: &str) -> Result<()> {
    let shell = env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
    let status = Command::new(&shell)
        .args(["-l", "-c", line])
        .status()
        .with_context(|| format!("Could not start login shell {shell}"))?;

    if !status.success() {
        println!("Process exited with {status}");
    }
    Ok(())
}

fn display_path(path: &Path) -> String {
    if let Ok(home) = home_dir() {
        if let Ok(relative) = path.strip_prefix(&home) {
            return if relative.as_os_str().is_empty() {
                "~".to_string()
            } else {
                format!("~/{}", relative.display())
            };
        }
    }
    path.display().to_string()
}

fn print_help() {
    println!(
        "\
Slate commands:
  :help                 Show this help
  :doctor               Check the host environment
  :setup FILE           Install packages and configure the X session
  :run FILE             Start the configured X session
  :startup enable       Start Slate on tty1 after login
  :startup disable      Remove Slate login startup
  :exit                 Leave Slate

Linux commands are passed to your login shell. Use cd to change directory.
"
    );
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
        assert_eq!(
            render_xinitrc(&profile),
            "#!/bin/sh\n# Generated by Slate Script. Edit the .slate source instead.\n'openbox-session' &\nexec 'firefox'\n"
        );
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
}
