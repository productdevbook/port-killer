//! `pk helper`: install the privileged helper (`pkd --helper`) as a system
//! service: as root on macOS and Linux, so `pkd` can name the owners of
//! root's and other users' sockets (`sudo pk helper install`); as SYSTEM on
//! Windows, so `pkd` can count bytes per port (from an administrator
//! terminal).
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

#[cfg(all(unix, not(target_os = "macos")))]
const BINARY: &str = "/usr/local/libexec/portkiller-helper";
#[cfg(all(unix, not(target_os = "macos")))]
const UNIT: &str = "/etc/systemd/system/portkiller-helper.service";
#[cfg(all(unix, not(target_os = "macos")))]
pub const SOCKET: &str = "/run/portkiller/helper.sock";

#[cfg(unix)]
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

#[cfg(unix)]
pub fn uninstall() -> Result<bool> {
    if !Path::new(UNIT).exists() {
        return Ok(false);
    }
    stop();
    std::fs::remove_file(UNIT).map_err(needs_root)?;
    let _ = std::fs::remove_file(BINARY);
    let _ = std::fs::remove_file(SOCKET);
    // The helper's watch on failed binds (Linux): its trace, then its probe
    for tracefs in ["/sys/kernel/tracing", "/sys/kernel/debug/tracing"] {
        let tracefs = Path::new(tracefs);
        let _ = std::fs::remove_dir(tracefs.join("instances/portkiller"));
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .append(true)
            .open(tracefs.join("dynamic_events"))
        {
            use std::io::Write;
            let _ = f.write_all(b"-:portkiller/bind\n");
        }
    }
    Ok(true)
}

#[cfg(unix)]
pub fn is_installed() -> bool {
    Path::new(UNIT).exists()
}

/// Whether a helper answers on the socket
#[cfg(unix)]
pub fn answers() -> bool {
    std::os::unix::net::UnixStream::connect(SOCKET).is_ok()
}

#[cfg(unix)]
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

#[cfg(all(unix, not(target_os = "macos")))]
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

#[cfg(all(unix, not(target_os = "macos")))]
fn start() -> Result<()> {
    run(Command::new("systemctl").arg("daemon-reload"))?;
    run(Command::new("systemctl").args(["enable", "--now", "portkiller-helper.service"]))?;
    // Pick up a new binary when it was already running
    run(Command::new("systemctl").args(["restart", "portkiller-helper.service"]))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn stop() {
    let _ = Command::new("systemctl")
        .args(["disable", "--now", "portkiller-helper.service"])
        .status();
}

/// What the installed helper gives `pkd`, for `pk helper install`
#[cfg(unix)]
pub const GIVES: &str = if cfg!(target_os = "linux") {
    "pkd now sees every listener's owner, and who fails to get a taken port"
} else {
    "pkd now sees every listener's owner"
};
#[cfg(windows)]
pub const GIVES: &str = "pkd now counts bytes in and out per port";

#[cfg(windows)]
const BINARY: &str = r"C:\Program Files\PortKiller\portkiller-helper.exe";
#[cfg(windows)]
pub const SOCKET: &str = r"\\.\pipe\portkiller-helper";
#[cfg(windows)]
const TASK: &str = r"PortKiller\helper";

/// A SYSTEM task that starts at boot, with no run-time limit (which
/// `schtasks /Create` flags can't lift) and restarts if it fails
#[cfg(windows)]
fn task_xml() -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Description>PortKiller helper: counts bytes per TCP connection for pkd</Description></RegistrationInfo>
  <Triggers><BootTrigger><Enabled>true</Enabled></BootTrigger></Triggers>
  <Principals><Principal id="System"><UserId>S-1-5-18</UserId><RunLevel>HighestAvailable</RunLevel></Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <RestartOnFailure><Interval>PT1M</Interval><Count>999</Count></RestartOnFailure>
  </Settings>
  <Actions Context="System"><Exec><Command>{BINARY}</Command><Arguments>--helper</Arguments></Exec></Actions>
</Task>
"#
    )
}

#[cfg(windows)]
pub fn install(pkd: &Path) -> Result<()> {
    let binary = Path::new(BINARY);
    if let Some(dir) = binary.parent() {
        std::fs::create_dir_all(dir).map_err(needs_admin)?;
    }
    // A running helper holds its exe open: stop it before replacing it
    stop();
    for attempt in 0.. {
        match std::fs::copy(pkd, binary) {
            Ok(_) => break,
            Err(e) if attempt < 20 && e.raw_os_error() == Some(32) => {
                std::thread::sleep(std::time::Duration::from_millis(100))
            }
            Err(e) => return Err(needs_admin(e)),
        }
    }
    let file = std::env::temp_dir().join(format!("portkiller-helper-{}.xml", std::process::id()));
    let mut bytes = vec![0xFF, 0xFE];
    for unit in task_xml().encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    std::fs::write(&file, bytes)?;
    let created = run(Command::new("schtasks")
        .args(["/Create", "/F", "/TN", TASK, "/XML"])
        .arg(&file));
    let _ = std::fs::remove_file(&file);
    created?;
    run(Command::new("schtasks").args(["/Run", "/TN", TASK]))
}

#[cfg(windows)]
pub fn uninstall() -> Result<bool> {
    if !is_installed() {
        return Ok(false);
    }
    stop();
    run(Command::new("schtasks").args(["/Delete", "/F", "/TN", TASK]))?;
    // The exe may take a moment to be released after the task ends
    for _ in 0..20 {
        if std::fs::remove_file(BINARY).is_ok() || !Path::new(BINARY).exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Ok(true)
}

#[cfg(windows)]
fn stop() {
    let _ = Command::new("schtasks")
        .args(["/End", "/TN", TASK])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

#[cfg(windows)]
pub fn is_installed() -> bool {
    Command::new("schtasks")
        .args(["/Query", "/TN", TASK])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Whether a helper answers on the pipe
#[cfg(windows)]
pub fn answers() -> bool {
    std::fs::OpenOptions::new().read(true).open(SOCKET).is_ok()
}

#[cfg(windows)]
fn needs_admin(e: std::io::Error) -> anyhow::Error {
    if e.kind() == std::io::ErrorKind::PermissionDenied {
        anyhow::anyhow!("installing the helper needs an administrator terminal")
    } else {
        e.into()
    }
}
