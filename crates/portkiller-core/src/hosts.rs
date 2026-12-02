//! Names from the hosts file for the addresses ports listen on.
//!
//! Tools like kubefwd give each forwarded service its own loopback address
//! (`127.1.29.1`) and a line in the hosts file, so the address alone says
//! nothing; the name does.

use std::collections::HashMap;
use std::net::IpAddr;
use std::path::PathBuf;

/// Names every system gives its loopback and broadcast addresses
const STANDARD: &[&str] = &[
    "localhost",
    "localhost.localdomain",
    "broadcasthost",
    "ip6-localhost",
    "ip6-loopback",
];

/// Address → names, in file order
pub type Hosts = HashMap<IpAddr, Vec<String>>;

/// The system hosts file
pub fn path() -> PathBuf {
    if cfg!(windows) {
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        PathBuf::from(root).join(r"System32\drivers\etc\hosts")
    } else {
        "/etc/hosts".into()
    }
}

/// The system hosts file, parsed; empty when it can't be read
pub fn read() -> Hosts {
    std::fs::read_to_string(path())
        .map(|text| parse(&text))
        .unwrap_or_default()
}

/// Names for each address, leaving out comments and the standard
/// localhost names
pub fn parse(text: &str) -> Hosts {
    let mut hosts = Hosts::new();
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or_default();
        let mut fields = line.split_whitespace();
        let Some(addr) = fields.next().and_then(|a| a.parse::<IpAddr>().ok()) else {
            continue;
        };
        for name in fields {
            if STANDARD.contains(&name.to_ascii_lowercase().as_str()) {
                continue;
            }
            let names = hosts.entry(addr).or_default();
            if !names.iter().any(|n| n == name) {
                names.push(name.to_string());
            }
        }
    }
    hosts.retain(|_, names| !names.is_empty());
    hosts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_per_address_without_standard_ones() {
        let hosts = parse(
            "# kubefwd\n\
             127.0.0.1\tlocalhost\n\
             ::1 localhost ip6-localhost ip6-loopback\n\
             255.255.255.255 broadcasthost\n\
             127.1.29.1       prometheus-pushgateway.monitoring prometheus-pushgateway-monitoring # added\n\
             127.1.29.1 prometheus-pushgateway.monitoring\n\
             not-an-ip foo\n\
             10.0.0.5 db.local\n",
        );
        assert_eq!(hosts.len(), 2);
        assert_eq!(
            hosts[&"127.1.29.1".parse::<IpAddr>().unwrap()],
            [
                "prometheus-pushgateway.monitoring",
                "prometheus-pushgateway-monitoring"
            ]
        );
        assert_eq!(hosts[&"10.0.0.5".parse::<IpAddr>().unwrap()], ["db.local"]);
    }
}
