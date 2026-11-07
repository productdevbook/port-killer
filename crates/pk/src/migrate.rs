//! `pk migrate`: bring v3 app settings into `config.toml`
//!
//! v3 kept settings per app: UserDefaults on macOS (`com.portkiller.app`),
//! `%LOCALAPPDATA%\PortKiller\settings.json` on Windows and
//! `~/.config/port-killer/config.json` on Linux. Favorites, watched ports,
//! auto-kill rules, the refresh interval and "hide system processes" map onto
//! v4 settings and rules. Kubernetes forwards become routes. Running it twice
//! adds nothing new: migrated rules have fixed ids.

use anyhow::{Context, Result, bail};
use portkiller_core::KillMode;
use portkiller_proto::{Action, Condition, Config, RouteKind, RouteSpec, Rule, Trigger};
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// Settings read from one v3 app
#[derive(Debug, Default, PartialEq)]
pub struct V3 {
    pub source: String,
    pub favorites: Vec<u16>,
    pub watched: Vec<Watched>,
    pub auto_kill: Vec<AutoKill>,
    pub refresh_secs: Option<u64>,
    pub hide_system: Option<bool>,
    pub forwards: Vec<Forward>,
    pub forwards_auto_start: bool,
    /// Settings v4 has no place for, by name
    pub unsupported: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Watched {
    // PascalCase too: hand-edited or older Windows settings
    #[serde(alias = "Port")]
    pub port: u16,
    #[serde(default = "yes", alias = "NotifyOnStart")]
    pub notify_on_start: bool,
    #[serde(default = "yes", alias = "NotifyOnStop")]
    pub notify_on_stop: bool,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoKill {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub process_pattern: String,
    /// 0 means any port
    #[serde(default)]
    pub port: u16,
    pub timeout_minutes: u32,
    #[serde(default = "yes")]
    pub notify_before_kill: bool,
    #[serde(default = "yes")]
    pub is_enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Forward {
    pub name: String,
    pub namespace: String,
    pub service: String,
    pub local_port: u16,
    pub remote_port: u16,
    #[serde(default = "yes")]
    pub is_enabled: bool,
    #[serde(default)]
    pub kube_context: Option<String>,
}

fn yes() -> bool {
    true
}

impl Forward {
    pub fn spec(&self) -> RouteSpec {
        RouteSpec {
            kind: RouteKind::Kubectl {
                context: self.kube_context.clone(),
                namespace: self.namespace.clone(),
                resource: format!("svc/{}", self.service),
                remote_port: self.remote_port,
            },
            local_port: self.local_port,
            expires_in_ms: None,
        }
    }
}

// ---- reading --------------------------------------------------------------

/// Every v3 settings store on this machine
pub fn discover() -> Result<Vec<V3>> {
    let mut found = Vec::new();
    if cfg!(target_os = "macos") {
        let out = std::process::Command::new("defaults")
            .args(["export", "com.portkiller.app", "-"])
            .stderr(std::process::Stdio::null())
            .output();
        if let Ok(out) = out {
            if out.status.success() && !out.stdout.is_empty() {
                found.push(from_plist(&out.stdout, "macOS app (com.portkiller.app)")?);
            }
        }
    }
    for path in json_paths() {
        if path.is_file() {
            found.push(read_file(&path)?);
        }
    }
    Ok(found)
}

fn json_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if cfg!(windows) {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            paths.push(
                PathBuf::from(local)
                    .join("PortKiller")
                    .join("settings.json"),
            );
        }
    } else if let Some(home) = std::env::var_os("HOME") {
        // The GTK app ignored XDG_CONFIG_HOME
        paths.push(PathBuf::from(home).join(".config/port-killer/config.json"));
    }
    paths
}

/// A v3 file given by hand: an exported `.plist`, or either JSON file
pub fn read_file(path: &Path) -> Result<V3> {
    let bytes = std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    let source = path.display().to_string();
    if path.extension().is_some_and(|e| e == "plist") {
        return from_plist(&bytes, &source);
    }
    from_json(&bytes, &source)
}

/// UserDefaults through the `Defaults` package: Codable values are JSON
/// strings, sets and primitives are plain plist values
pub fn from_plist(bytes: &[u8], source: &str) -> Result<V3> {
    let root: plist::Value = plist::from_bytes(bytes).context("not a property list")?;
    let dict = root
        .as_dictionary()
        .context("property list is not a dictionary")?;
    let mut v3 = V3 {
        source: source.into(),
        ..Default::default()
    };
    let json_items = |key: &str| -> Vec<String> {
        dict.get(key)
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_string().map(String::from))
                    .collect()
            })
            .unwrap_or_default()
    };
    if let Some(a) = dict.get("favorites").and_then(|v| v.as_array()) {
        v3.favorites = a
            .iter()
            // Integers from the app; other writers may store reals
            .filter_map(|v| {
                v.as_signed_integer()
                    .or_else(|| v.as_real().filter(|r| r.fract() == 0.0).map(|r| r as i64))
            })
            .filter_map(|n| u16::try_from(n).ok())
            .collect();
    }
    v3.watched = json_items("watchedPorts")
        .iter()
        .filter_map(|s| serde_json::from_str(s).ok())
        .collect();
    v3.auto_kill = json_items("autoKillRules")
        .iter()
        .filter_map(|s| serde_json::from_str(s).ok())
        .collect();
    v3.forwards = json_items("portForwardConnections")
        .iter()
        .filter_map(|s| serde_json::from_str(s).ok())
        .collect();
    v3.refresh_secs = dict
        .get("refreshInterval")
        .and_then(|v| v.as_signed_integer())
        .and_then(|n| u64::try_from(n).ok());
    v3.hide_system = dict.get("hideSystemProcesses").and_then(|v| v.as_boolean());
    v3.forwards_auto_start = dict
        .get("portForwardAutoStart")
        .and_then(|v| v.as_boolean())
        .unwrap_or(false);
    let unsupported = [
        ("notifyProcessTypes", "notifications by process type"),
        ("portCustomizations", "port names and notes"),
        ("customNamespaces", "saved Kubernetes namespaces"),
    ];
    for (key, what) in unsupported {
        let used = match dict.get(key) {
            Some(plist::Value::Array(a)) => !a.is_empty(),
            Some(plist::Value::Dictionary(d)) => !d.is_empty(),
            Some(_) => true,
            None => false,
        };
        if used {
            v3.unsupported.push(what.into());
        }
    }
    Ok(v3)
}

/// Windows (`PascalCase` keys) or Linux (`snake_case` keys)
pub fn from_json(bytes: &[u8], source: &str) -> Result<V3> {
    // Notepad and PowerShell 5 write a UTF-8 BOM
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let root: serde_json::Value = serde_json::from_slice(bytes).context("not JSON")?;
    let Some(obj) = root.as_object() else {
        bail!("{source} is not a JSON object");
    };
    let get = |names: &[&str]| names.iter().find_map(|n| obj.get(*n));
    let mut v3 = V3 {
        source: source.into(),
        ..Default::default()
    };
    if let Some(a) = get(&["Favorites", "favorites"]).and_then(|v| v.as_array()) {
        v3.favorites = a
            .iter()
            .filter_map(|v| v.as_u64())
            .filter_map(|n| u16::try_from(n).ok())
            .collect();
    }
    if let Some(w) = get(&["WatchedPorts"]) {
        v3.watched = serde_json::from_value(w.clone()).unwrap_or_default();
    }
    v3.refresh_secs = get(&["RefreshInterval"]).and_then(|v| v.as_u64());
    v3.hide_system = get(&["hide_system_processes"]).and_then(|v| v.as_bool());
    Ok(v3)
}

// ---- converting -----------------------------------------------------------

#[derive(Debug, Default, PartialEq)]
pub struct Outcome {
    pub favorites: Vec<u16>,
    pub rules: Vec<String>,
    pub settings: Vec<String>,
    /// With `sync`: favorites and migrated rules the app no longer has
    pub removed: Vec<String>,
}

impl Outcome {
    pub fn is_empty(&self) -> bool {
        self.favorites.is_empty()
            && self.rules.is_empty()
            && self.settings.is_empty()
            && self.removed.is_empty()
    }
}

/// Merge v3 settings into `config`, keeping what is already there.
///
/// With `sync` the app stays the editor: favorites and the migrated
/// (`v3-…`) rules are made to match it, so an edit or a removal in the app
/// reaches pkd. Rules written anywhere else are never touched.
pub fn apply(v3: &V3, config: &mut Config, sync: bool) -> Outcome {
    let mut out = Outcome::default();
    if sync {
        config.favorites.retain(|p| {
            let keep = v3.favorites.contains(p);
            if !keep {
                out.removed.push(format!("favorite :{p}"));
            }
            keep
        });
    }
    for &port in &v3.favorites {
        if port > 0 && !config.favorites.contains(&port) {
            config.favorites.push(port);
            out.favorites.push(port);
        }
    }

    let wanted = rules_of(v3);
    if sync {
        config.rules.retain(|r| {
            let keep = !r.id.starts_with("v3-") || wanted.iter().any(|w| w.id == r.id);
            if !keep {
                out.removed.push(r.name.clone());
            }
            keep
        });
    }
    for rule in wanted {
        match config.rules.iter_mut().find(|r| r.id == rule.id) {
            None => {
                out.rules.push(rule.name.clone());
                config.rules.push(rule);
            }
            Some(have) if sync && *have != rule => {
                out.rules.push(format!("{} (updated)", rule.name));
                *have = rule;
            }
            Some(_) => {}
        }
    }

    if let Some(secs) = v3.refresh_secs {
        let ms = secs.max(1) * 1_000;
        if config.scan.min_interval_ms != ms {
            config.scan.min_interval_ms = ms;
            config.scan.max_interval_ms = config.scan.max_interval_ms.max(ms);
            out.settings
                .push(format!("scan every {secs}s at the fastest"));
        }
    }
    if let Some(hide) = v3.hide_system {
        if config.scan.hide_system != hide {
            config.scan.hide_system = hide;
            out.settings.push(format!(
                "{} system processes",
                if hide { "hide" } else { "show" }
            ));
        }
    }
    out
}

/// Watched ports and auto-kill rules as v4 rules, with fixed ids
fn rules_of(v3: &V3) -> Vec<Rule> {
    let mut out = Vec::new();
    for w in &v3.watched {
        let port = vec![Condition::Port {
            from: w.port,
            to: w.port,
        }];
        let notify = vec![Action::Notify { message: None }];
        if w.notify_on_start {
            out.push(Rule {
                    id: format!("v3-watch-{}-opened", w.port),
                    name: format!("Notify when :{} starts", w.port),
                    enabled: true,
                    when: Trigger::Opened,
                    conditions: port.clone(),
                    then: notify.clone(),
                });
        }
        if w.notify_on_stop {
            out.push(Rule {
                    id: format!("v3-watch-{}-closed", w.port),
                    name: format!("Notify when :{} stops", w.port),
                    enabled: true,
                    when: Trigger::Closed,
                    conditions: port,
                    then: notify,
                });
        }
    }
    for k in &v3.auto_kill {
        let mut conditions = Vec::new();
        if !k.process_pattern.trim().is_empty() {
            conditions.push(Condition::Process {
                contains: k.process_pattern.trim().into(),
            });
        }
        if k.port > 0 {
            conditions.push(Condition::Port {
                from: k.port,
                to: k.port,
            });
        }
        if conditions.is_empty() {
            // v3 would not save a rule matching everything; neither do we
            continue;
        }
        conditions.push(Condition::UptimeOver {
            minutes: k.timeout_minutes.max(1),
        });
        let mut then = vec![Action::Kill {
            mode: KillMode::Graceful,
        }];
        if k.notify_before_kill {
            then.push(Action::Notify { message: None });
        }
        let name = if k.name.trim().is_empty() {
            format!("Stop after {} min", k.timeout_minutes)
        } else {
            k.name.trim().to_string()
        };
        out.push(Rule {
                id: format!("v3-autokill-{}", k.id.to_lowercase()),
                name,
                enabled: k.is_enabled,
                when: Trigger::Every { minutes: 1 },
                conditions,
                then,
            });
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLIST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>favorites</key><array><integer>3000</integer><integer>5432</integer></array>
  <key>watchedPorts</key><array>
    <string>{"id":"6F1C0C0E-1111-2222-3333-444455556666","port":8080,"notifyOnStart":true,"notifyOnStop":false}</string>
  </array>
  <key>autoKillRules</key><array>
    <string>{"id":"A1B2C3D4-0000-0000-0000-000000000001","name":"Kill stale node","processPattern":"node*","port":0,"timeoutMinutes":45,"notifyBeforeKill":true,"isEnabled":true}</string>
    <string>{"id":"A1B2C3D4-0000-0000-0000-000000000002","name":"","processPattern":"","port":0,"timeoutMinutes":30,"notifyBeforeKill":false,"isEnabled":true}</string>
  </array>
  <key>portForwardConnections</key><array>
    <string>{"id":"B0000000-0000-0000-0000-000000000001","name":"payments","namespace":"pay","service":"payments","localPort":9443,"remotePort":443,"isEnabled":true,"autoReconnect":true,"useDirectExec":true,"kubeContext":"prod-eu"}</string>
  </array>
  <key>portForwardAutoStart</key><true/>
  <key>refreshInterval</key><integer>3</integer>
  <key>hideSystemProcesses</key><false/>
  <key>notifyProcessTypes</key><array><string>Database</string></array>
  <key>cloudflaredProtocol</key><string>"http2"</string>
</dict>
</plist>"#;

    #[test]
    fn reads_the_macos_app() {
        let v3 = from_plist(PLIST.as_bytes(), "test").unwrap();
        assert_eq!(v3.favorites, [3000, 5432]);
        assert_eq!(v3.watched.len(), 1);
        assert!(!v3.watched[0].notify_on_stop);
        assert_eq!(v3.auto_kill.len(), 2);
        assert_eq!(v3.auto_kill[0].process_pattern, "node*");
        assert_eq!(v3.forwards[0].spec().local_port, 9443);
        assert!(v3.forwards_auto_start);
        assert_eq!(v3.refresh_secs, Some(3));
        assert_eq!(v3.hide_system, Some(false));
        assert_eq!(v3.unsupported, ["notifications by process type"]);
    }

    #[test]
    fn converts_to_rules_once() {
        let v3 = from_plist(PLIST.as_bytes(), "test").unwrap();
        let mut config = Config::default();
        let out = apply(&v3, &mut config, false);
        assert_eq!(out.favorites, [3000, 5432]);
        assert_eq!(
            out.rules,
            ["Notify when :8080 starts", "Kill stale node"],
            "the match-everything auto-kill rule is dropped"
        );
        assert_eq!(config.scan.min_interval_ms, 3_000);
        assert!(!config.scan.hide_system);
        let kill = &config.rules[1];
        assert_eq!(kill.when, Trigger::Every { minutes: 1 });
        assert_eq!(
            kill.conditions,
            [
                Condition::Process {
                    contains: "node*".into()
                },
                Condition::UptimeOver { minutes: 45 }
            ]
        );
        // Survives a TOML round trip
        let text = toml::to_string_pretty(&config).unwrap();
        assert_eq!(toml::from_str::<Config>(&text).unwrap(), config);

        assert!(apply(&v3, &mut config, false).is_empty());
    }

    #[test]
    fn sync_follows_the_app() {
        let mut v3 = from_plist(PLIST.as_bytes(), "test").unwrap();
        let mut config = Config::default();
        config.favorites.push(9999);
        config.rules.push(Rule {
            id: "mine".into(),
            name: "Written by hand".into(),
            enabled: true,
            when: Trigger::Opened,
            conditions: vec![],
            then: vec![Action::Notify { message: None }],
        });
        apply(&v3, &mut config, true);
        assert_eq!(config.favorites, [3000, 5432], "favorites follow the app");

        // The app drops the watched port and changes the auto-kill timeout
        v3.watched.clear();
        v3.auto_kill[0].timeout_minutes = 10;
        v3.favorites.retain(|&p| p != 5432);
        let out = apply(&v3, &mut config, true);
        assert_eq!(out.removed, ["favorite :5432", "Notify when :8080 starts"]);
        assert_eq!(out.rules, ["Kill stale node (updated)"]);
        let ids: Vec<&str> = config.rules.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, ["mine", "v3-autokill-a1b2c3d4-0000-0000-0000-000000000001"]);
        assert!(apply(&v3, &mut config, true).is_empty());

        // Without sync nothing is ever removed
        v3.auto_kill.clear();
        assert!(apply(&v3, &mut config, false).removed.is_empty());
        assert_eq!(config.rules.len(), 2);
    }

    #[test]
    fn reads_windows_and_linux_files() {
        let win = br#"{
          "Favorites": [3000],
          "WatchedPorts": [{"id":"0b9c1d2e-0000-0000-0000-000000000000","port":5173,"notifyOnStart":false,"notifyOnStop":true}],
          "RefreshInterval": 10,
          "CloudflaredProtocol": "quic",
          "AutoStart": false
        }"#;
        let v3 = from_json(win, "win").unwrap();
        assert_eq!(v3.favorites, [3000]);
        assert_eq!(v3.watched[0].port, 5173);
        assert_eq!(v3.refresh_secs, Some(10));
        let mut config = Config::default();
        assert_eq!(apply(&v3, &mut config, false).rules, ["Notify when :5173 stops"]);

        let linux =
            br#"{"favorites": [8000, 8000], "use_tree_view": true, "hide_system_processes": true}"#;
        let v3 = from_json(linux, "linux").unwrap();
        let mut config = Config::default();
        let out = apply(&v3, &mut config, false);
        assert_eq!(out.favorites, [8000]);
        assert!(
            out.settings.is_empty(),
            "hide_system is already the default"
        );
    }
}
