//! Running `pk` on another machine over SSH
//!
//! Agentless: the remote only needs `pk` installed. The remote login shell
//! decides how a command line is parsed, so one cheap probe tells POSIX sh,
//! Windows cmd and PowerShell apart (Windows OpenSSH may use either).

/// Where `pk` usually lives when a non-interactive POSIX shell skips the
/// user's profile
const POSIX_PATH: &str = "$HOME/.cargo/bin:$HOME/.local/bin:/opt/homebrew/bin:/usr/local/bin:$PATH";

/// The shell that runs commands on the remote
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shell {
    Posix,
    Cmd,
    PowerShell,
}

/// Prints `Windows_NT` first under cmd, second under PowerShell, and
/// neither under sh
pub const PROBE: &str = "echo %OS% $env:OS";

impl Shell {
    pub fn from_probe(output: &str) -> Self {
        let words: Vec<&str> = output.split_whitespace().collect();
        match (words.first(), words.get(1)) {
            (Some(&"Windows_NT"), _) => Self::Cmd,
            (_, Some(&"Windows_NT")) => Self::PowerShell,
            _ => Self::Posix,
        }
    }

    /// The remote command line for `pk <args>`. The arguments travel as
    /// one hex token so no shell (and no Windows PowerShell 5.1 native
    /// argument mangling) ever re-parses them.
    pub fn command_line(self, pk_args: &[String]) -> String {
        let token = encode_argv(pk_args);
        match self {
            Self::Posix => format!("PATH=\"{POSIX_PATH}\" exec pk {ARGV_FLAG} {token}"),
            Self::PowerShell => format!("& pk {ARGV_FLAG} {token}"),
            Self::Cmd => format!("pk {ARGV_FLAG} {token}"),
        }
    }
}

/// `pk --remote-argv <hex of a JSON string array>` runs those arguments
pub const ARGV_FLAG: &str = "--remote-argv";

pub fn encode_argv(args: &[String]) -> String {
    let json = serde_json::to_string(args).unwrap_or_else(|_| "[]".into());
    json.bytes().map(|b| format!("{b:02x}")).collect()
}

pub fn decode_argv(token: &str) -> Option<Vec<String>> {
    if token.len() % 2 != 0 {
        return None;
    }
    let bytes: Option<Vec<u8>> = (0..token.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(token.get(i..i + 2)?, 16).ok())
        .collect();
    serde_json::from_slice(&bytes?).ok()
}

fn base(target: &str) -> Vec<String> {
    vec![
        "-o".to_string(),
        "BatchMode=yes".into(),
        "-o".into(),
        "ConnectTimeout=5".into(),
        // Banners and key-exchange warnings would mix into pk's output
        "-o".into(),
        "LogLevel=ERROR".into(),
        // Long-lived bridges notice a dead network instead of hanging
        "-o".into(),
        "ServerAliveInterval=15".into(),
        "-o".into(),
        "ServerAliveCountMax=3".into(),
        target.to_string(),
    ]
}

/// Arguments for `ssh` that print the probe on `target`
pub fn probe_args(target: &str) -> Vec<String> {
    let mut args = base(target);
    args.push(PROBE.into());
    args
}

/// Arguments for `ssh` that run `pk <args>` on `target` (`user@host` or an
/// alias from `~/.ssh/config`)
pub fn ssh_args(target: &str, shell: Shell, pk_args: &[String], tty: bool) -> Vec<String> {
    let mut args = base(target);
    if tty {
        args.insert(0, "-t".into());
    }
    args.push(shell.command_line(pk_args));
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args() -> Vec<String> {
        vec![
            "free".into(),
            "3000".into(),
            "--".into(),
            "echo it's".into(),
        ]
    }

    #[test]
    fn tells_shells_apart() {
        assert_eq!(Shell::from_probe("%OS% :OS\n"), Shell::Posix);
        assert_eq!(Shell::from_probe("Windows_NT $env:OS\r\n"), Shell::Cmd);
        assert_eq!(Shell::from_probe("%OS% Windows_NT\r\n"), Shell::PowerShell);
    }

    #[test]
    fn arguments_survive_the_round_trip() {
        let line = Shell::PowerShell.command_line(&args());
        let token = line.rsplit(' ').next().unwrap();
        assert!(token.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(decode_argv(token), Some(args()));
        assert!(
            Shell::Posix
                .command_line(&args())
                .contains("exec pk --remote-argv ")
        );
        assert_eq!(decode_argv("zz"), None);
    }
}
