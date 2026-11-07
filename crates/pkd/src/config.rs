//! `config.toml`, shared by the daemon, the CLI and every shell

use crate::daemon::Daemon;
use anyhow::{Context, Result};
use portkiller_proto::Config;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

pub fn load(path: &Path) -> Result<Config> {
    match std::fs::read_to_string(path) {
        Ok(text) => toml::from_str(&text).with_context(|| format!("invalid {}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
        Err(e) => Err(e).with_context(|| format!("cannot read {}", path.display())),
    }
}

pub fn save(path: &Path, config: &Config) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = toml::to_string_pretty(config)?;
    // Write then rename, so a crash never leaves half a config behind
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// Pick up edits made to the file by hand. A file that doesn't parse is
/// reported once and the running config stays as it was.
pub async fn watch(daemon: Arc<Daemon>) {
    let path = daemon.paths.config.clone();
    let stamp = |p: &Path| {
        std::fs::metadata(p)
            .ok()
            .map(|m| (m.modified().unwrap_or(SystemTime::UNIX_EPOCH), m.len()))
    };
    let mut seen = stamp(&path);
    // Made once: it hears `notify_waiters` even while we are mid-reload
    let shutdown = daemon.shutdown.notified();
    tokio::pin!(shutdown);
    loop {
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(2)) => {}
            _ = &mut shutdown => return,
        }
        let now = stamp(&path);
        if now == seen {
            continue;
        }
        seen = now;
        match load(&path) {
            Ok(c) => {
                let mut current = daemon.config.write().await;
                if *current != c {
                    *current = c;
                    drop(current);
                    tracing::info!(path = %path.display(), "config reloaded");
                    daemon.wake.notify_one();
                }
            }
            Err(e) => tracing::warn!(error = format!("{e:#}"), "config not reloaded"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use portkiller_proto::{Action, Rule, Trigger};

    #[test]
    fn round_trips_rules_through_toml() {
        let dir = std::env::temp_dir().join(format!("pkd-config-{}", std::process::id()));
        let path = dir.join("config.toml");
        let mut config = Config::default();
        config.rules.push(Rule {
            id: "r1".into(),
            name: "Notify on :3000".into(),
            enabled: true,
            when: Trigger::Opened,
            conditions: vec![],
            then: vec![Action::Notify { message: None }],
        });
        save(&path, &config).unwrap();
        assert_eq!(load(&path).unwrap(), config);
        assert_eq!(load(&dir.join("missing.toml")).unwrap(), Config::default());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
