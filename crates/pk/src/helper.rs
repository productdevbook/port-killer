//! `pk helper`: install the privileged helper (`pkd --helper` as root) as a
//! system service, so `pkd` can name the owners of root's and other users'
//! sockets. Needs root (`sudo pk helper install`).
//!
//! The binary is copied to a root-owned place first: a root service must
//! never run a file the user can overwrite.

use anyhow::{Context, Result, bail};
use std::path::Path;
use std::process::Command;

#[cfg(target_os = "macos")]
const BINARY: &str = "/Library/PrivilegedHelperTools/com.portkiller.helper";
#[cfg(target_os = "macos")]
const UNIT: &str = "/Library/LaunchDaemons/com.portkiller.helper.plist";
#[cfg(target_os = "macos")]
pub const SOCKET: &str = "/var/run/portkiller-helper.sock";

#[cfg(not(target_os = "macos"))]
const BINARY: &str = "/usr/local/libexec/portkiller-helper";
#[cfg(not(target_os = "macos"))]
const UNIT: &str = "/etc/systemd/system/portkiller-helper.service";
#[cfg(not(target_os = "macos"))]
pub const SOCKET: &str = "/run/portkiller/helper.sock";

pub fn install(pkd: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let binary = Path::new(BINARY);
    if let Some(dir) = binary.parent() {
        std::fs::create_dir_all(dir).map_err(needs_root)?;
    }
    // Replace, don't overwrite in place: the running helper keeps its inode
    let staged = binary.with_extension("new");
    std::fs::copy(pkd, &staged).map_err(needs_root)?;
    std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o755))?;
    std::fs::rename(&staged, binary)?;
    std::fs::write(UNIT, unit()).map_err(needs_root)?;
    start()
}

pub fn uninstall() -> Result<bool> {
    if !Path::new(UNIT).exists() {
        return Ok(false);
    }
    stop();
    std::fs::remove_file(UNIT).map_err(needs_root)?;
    let _ = std::fs::remove_file(BINARY);
    let _ = std::fs::remove_file(SOCKET);
    Ok(true)
}

pub fn is_installed() -> bool {
    Path::new(UNIT).exists()
}

/// Whether a helper answers on the socket
pub fn answers() -> bool {
    std::os::unix::net::UnixStream::connect(SOCKET).is_ok()
}

fn needs_root(e: std::io::Error) -> anyhow::Error {
    if e.kind() == std::io::ErrorKind::PermissionDenied {
        anyhow::anyhow!("installing the helper needs root: sudo pk helper install")
    } else {
        e.into()
    }
}

fn run(cmd: &mut Command) -> Result<()> {
    let status = cmd
        .status()
        .with_context(|| format!("cannot run {:?}", cmd.get_program()))?;
    if !status.success() {
        bail!("{:?} failed ({status})", cmd.get_program());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn unit() -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key><string>com.portkiller.helper</string>
    <key>ProgramArguments</key>
    <array><string>{BINARY}</string><string>--helper</string><string>--socket</string><string>{SOCKET}</string></array>
    <key>RunAtLoad</key><true/>
    <key>KeepAlive</key><true/>
</dict>
</plist>
"#
    )
}

#[cfg(target_os = "macos")]
fn start() -> Result<()> {
    // A previous copy may still be loaded
    let _ = Command::new("launchctl")
        .args(["bootout", "system", UNIT])
        .status();
    run(Command::new("launchctl").args(["bootstrap", "system", UNIT]))
}

#[cfg(target_os = "macos")]
fn stop() {
    let _ = Command::new("launchctl")
        .args(["bootout", "system", UNIT])
        .status();
}

#[cfg(not(target_os = "macos"))]
fn unit() -> String {
    format!(
        "[Unit]\n\
         Description=PortKiller helper: names the owners of root's and other users' listening sockets\n\
         \n\
         [Service]\n\
         ExecStart={BINARY} --helper --socket {SOCKET}\n\
         Restart=on-failure\n\
         # Read-only: it scans and answers, nothing else\n\
         NoNewPrivileges=yes\n\
         ProtectSystem=strict\n\
         ProtectHome=read-only\n\
         RuntimeDirectory=portkiller\n\
         RuntimeDirectoryMode=0755\n\
         \n\
         [Install]\n\
         WantedBy=multi-user.target\n"
    )
}

#[cfg(not(target_os = "macos"))]
fn start() -> Result<()> {
    run(Command::new("systemctl").arg("daemon-reload"))?;
    run(Command::new("systemctl").args(["enable", "--now", "portkiller-helper.service"]))?;
    // Pick up a new binary when it was already running
    run(Command::new("systemctl").args(["restart", "portkiller-helper.service"]))
}

#[cfg(not(target_os = "macos"))]
fn stop() {
    let _ = Command::new("systemctl")
        .args(["disable", "--now", "portkiller-helper.service"])
        .status();
}
