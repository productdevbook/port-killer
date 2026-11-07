//! `pk daemon install / uninstall`: start `pkd` at login
//!
//! One user-level login item per platform, no root needed: a launchd agent on
//! macOS, a systemd user unit on Linux, a Task Scheduler logon task on
//! Windows. The service manager owns the process from then on.

use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(target_os = "macos")]
const LABEL: &str = "dev.portkiller.pkd";

/// Where the login item lives and which manager runs it
pub fn describe() -> &'static str {
    if cfg!(target_os = "macos") {
        "launchd agent"
    } else if cfg!(windows) {
        "Task Scheduler logon task"
    } else {
        "systemd user unit"
    }
}

pub fn is_installed() -> bool {
    if cfg!(windows) {
        quiet(Command::new("schtasks").args(["/Query", "/TN", &task_name()]))
    } else {
        item_path().is_ok_and(|p| p.is_file())
    }
}

pub fn install(pkd: &Path, log: &Path) -> Result<()> {
    let pkd = pkd.canonicalize().unwrap_or_else(|_| pkd.to_path_buf());
    // canonicalize gives `\\?\C:\…` on Windows; Task Scheduler shows it as is
    let pkd = match pkd.to_str().and_then(|p| p.strip_prefix(r"\\?\")) {
        Some(plain) if !plain.starts_with("UNC") => PathBuf::from(plain),
        _ => pkd,
    };
    platform::install(&pkd, log)
}

pub fn uninstall() -> Result<bool> {
    platform::uninstall()
}

#[cfg_attr(windows, allow(dead_code))]
fn item_path() -> Result<PathBuf> {
    let home = || {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .context("HOME is not set")
    };
    if cfg!(target_os = "macos") {
        Ok(home()?.join("Library/LaunchAgents/dev.portkiller.pkd.plist"))
    } else {
        let config = match std::env::var_os("XDG_CONFIG_HOME") {
            Some(c) => PathBuf::from(c),
            None => home()?.join(".config"),
        };
        Ok(config.join("systemd/user/pkd.service"))
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
fn task_name() -> String {
    "PortKiller\\pkd".into()
}

fn quiet(cmd: &mut Command) -> bool {
    cmd.stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn run(cmd: &mut Command) -> Result<()> {
    let out = cmd
        .output()
        .with_context(|| format!("cannot run {:?}", cmd.get_program()))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let msg = String::from_utf8_lossy(&out.stdout);
        bail!(
            "{:?} failed: {}",
            cmd.get_program(),
            if err.trim().is_empty() { msg } else { err }.trim()
        );
    }
    Ok(())
}

#[cfg(target_os = "macos")]
mod platform {
    use super::*;

    fn domain() -> String {
        // SAFETY: getuid has no preconditions
        format!("gui/{}", unsafe { libc_getuid() })
    }

    unsafe extern "C" {
        #[link_name = "getuid"]
        fn libc_getuid() -> u32;
    }

    fn xml(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    }

    pub fn install(pkd: &Path, log: &Path) -> Result<()> {
        let plist = item_path()?;
        std::fs::create_dir_all(plist.parent().unwrap())?;
        let log = xml(&log.display().to_string());
        std::fs::write(
            &plist,
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>{LABEL}</string>
  <key>ProgramArguments</key><array><string>{}</string></array>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><dict><key>SuccessfulExit</key><false/></dict>
  <key>ProcessType</key><string>Background</string>
  <key>StandardOutPath</key><string>{log}</string>
  <key>StandardErrorPath</key><string>{log}</string>
</dict>
</plist>
"#,
                xml(&pkd.display().to_string())
            ),
        )?;
        // Replace an older registration, then load the new one
        quiet(Command::new("launchctl").args(["bootout", &format!("{}/{LABEL}", domain())]));
        run(Command::new("launchctl")
            .args(["bootstrap", &domain()])
            .arg(&plist))
    }

    pub fn uninstall() -> Result<bool> {
        let plist = item_path()?;
        if !plist.is_file() {
            return Ok(false);
        }
        quiet(Command::new("launchctl").args(["bootout", &format!("{}/{LABEL}", domain())]));
        std::fs::remove_file(&plist)?;
        Ok(true)
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod platform {
    use super::*;

    fn systemctl() -> Command {
        let mut c = Command::new("systemctl");
        c.arg("--user");
        c
    }

    pub fn install(pkd: &Path, _log: &Path) -> Result<()> {
        let unit = item_path()?;
        std::fs::create_dir_all(unit.parent().unwrap())?;
        // systemd splits ExecStart on spaces unless the path is quoted
        let exec = format!("\"{}\"", pkd.display().to_string().replace('"', "\\\""));
        std::fs::write(
            &unit,
            format!(
                "[Unit]\n\
                 Description=PortKiller daemon\n\
                 Documentation=https://github.com/productdevbook/port-killer\n\n\
                 [Service]\n\
                 ExecStart={exec}\n\
                 Restart=on-failure\n\
                 RestartSec=3\n\n\
                 [Install]\n\
                 WantedBy=default.target\n"
            ),
        )?;
        run(systemctl().arg("daemon-reload"))?;
        run(systemctl().args(["enable", "--now", "pkd.service"]))?;
        // Pick up a new binary when reinstalling over a running unit
        run(systemctl().args(["restart", "pkd.service"]))
    }

    pub fn uninstall() -> Result<bool> {
        let unit = item_path()?;
        if !unit.is_file() {
            return Ok(false);
        }
        quiet(systemctl().args(["disable", "--now", "pkd.service"]));
        std::fs::remove_file(&unit)?;
        quiet(systemctl().arg("daemon-reload"));
        Ok(true)
    }
}

#[cfg(windows)]
mod platform {
    use super::*;

    fn xml(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    }

    /// `schtasks /Create` flags cannot lift the 72-hour run limit, so the
    /// task is registered from XML. Task Scheduler only restarts tasks that
    /// fail to launch, so `pkd --supervise` restarts crashes itself.
    fn task_xml(pkd: &Path, log: &Path) -> String {
        format!(
            r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Description>PortKiller daemon</Description></RegistrationInfo>
  <Triggers><LogonTrigger><Enabled>true</Enabled><UserId>{user}</UserId></LogonTrigger></Triggers>
  <Principals><Principal id="Author"><UserId>{user}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>7</Priority>
  </Settings>
  <Actions Context="Author"><Exec><Command>{cmd}</Command><Arguments>--supervise --log-file "{log}"</Arguments></Exec></Actions>
</Task>
"#,
            user = xml(&whoami()),
            cmd = xml(&pkd.display().to_string()),
            log = xml(&log.display().to_string()),
        )
    }

    /// `DOMAIN\user` as Windows resolves it; USERDOMAIN reads WORKGROUP for
    /// local accounts in SSH sessions
    fn whoami() -> String {
        Command::new("whoami")
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| std::env::var("USERNAME").unwrap_or_default())
    }

    pub fn install(pkd: &Path, log: &Path) -> Result<()> {
        // schtasks wants the XML as UTF-16 with a BOM
        let file = log.with_file_name("pkd-task.xml");
        let mut bytes = vec![0xFF, 0xFE];
        for unit in task_xml(pkd, log).encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        std::fs::write(&file, bytes)?;
        let created = run(Command::new("schtasks")
            .args(["/Create", "/F", "/TN", &task_name(), "/XML"])
            .arg(&file));
        let _ = std::fs::remove_file(&file);
        created?;
        run(Command::new("schtasks").args(["/Run", "/TN", &task_name()]))
    }

    pub fn uninstall() -> Result<bool> {
        if !is_installed() {
            return Ok(false);
        }
        quiet(Command::new("schtasks").args(["/End", "/TN", &task_name()]));
        run(Command::new("schtasks").args(["/Delete", "/F", "/TN", &task_name()]))?;
        Ok(true)
    }
}
