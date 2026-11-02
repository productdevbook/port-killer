//! Running `pk` on another machine over SSH
//!
//! Agentless: the remote only needs `pk` on a common path. Non-interactive
//! SSH shells skip the user's profile, so the usual install locations are put
//! on PATH first. POSIX remotes only for now.

/// Where `pk` usually lives when it is not on the default PATH
const REMOTE_PATH: &str =
    "$HOME/.cargo/bin:$HOME/.local/bin:/opt/homebrew/bin:/usr/local/bin:$PATH";

/// Arguments for `ssh` that run `pk <args>` on `target` (`user@host` or an
/// alias from `~/.ssh/config`)
pub fn ssh_args(target: &str, pk_args: &[String], tty: bool) -> Vec<String> {
    let mut args = vec![
        "-o".to_string(),
        "BatchMode=yes".into(),
        "-o".into(),
        "ConnectTimeout=5".into(),
    ];
    if tty {
        args.push("-t".into());
    }
    let quoted: Vec<String> = pk_args.iter().map(|a| quote(a)).collect();
    args.push(target.to_string());
    args.push(format!(
        "PATH=\"{REMOTE_PATH}\" exec pk {}",
        quoted.join(" ")
    ));
    args
}

/// Single-quote for a POSIX shell
fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_arguments_for_the_remote_shell() {
        let args = ssh_args(
            "box",
            &[
                "free".into(),
                "3000".into(),
                "--".into(),
                "echo it's".into(),
            ],
            false,
        );
        assert_eq!(args[4], "box");
        assert!(args[5].ends_with(r"exec pk 'free' '3000' '--' 'echo it'\''s'"));
    }
}
