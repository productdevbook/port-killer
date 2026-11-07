//! Bytes in and out per listening port
//!
//! The OS keeps byte counters per TCP connection: `nettop` reads them on
//! macOS and `ss -ti` on Linux, neither needing root. A [`Meter`] turns those
//! running totals into "bytes since the last scan" per local port. A
//! connection that opens and closes between two scans is still missed;
//! catching those needs a kernel hook (eBPF, Network Extension, ETW).
//! Windows only exposes per-connection bytes to administrators, so there is
//! no reading there yet.

use std::collections::HashMap;
use std::process::Command;

/// One TCP connection's running totals, from the local side
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conn {
    /// Identifies the connection between reads (local and remote address)
    pub key: String,
    pub local_port: u16,
    pub bytes_in: u64,
    pub bytes_out: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Bytes {
    pub bytes_in: u64,
    pub bytes_out: u64,
}

/// Turns running totals into per-scan amounts
#[derive(Debug, Default)]
pub struct Meter {
    last: Option<HashMap<String, (u64, u64)>>,
}

impl Meter {
    /// Bytes per local port since the previous call, for `ports` only (the
    /// listening ones, so the client half of a loopback pair isn't counted).
    /// The first call only takes a baseline, so a long-lived connection
    /// doesn't show up as one huge burst.
    pub fn update(&mut self, conns: &[Conn], ports: &[u16]) -> HashMap<u16, Bytes> {
        let mut out: HashMap<u16, Bytes> = HashMap::new();
        let mut now = HashMap::with_capacity(conns.len());
        for c in conns.iter().filter(|c| ports.contains(&c.local_port)) {
            now.insert(c.key.clone(), (c.bytes_in, c.bytes_out));
            let Some(last) = &self.last else { continue };
            // A connection new since the last scan counts in full; a reused
            // key whose counters went down is a new connection too
            let (in0, out0) = match last.get(&c.key) {
                Some(&(i, o)) if i <= c.bytes_in && o <= c.bytes_out => (i, o),
                _ => (0, 0),
            };
            let b = out.entry(c.local_port).or_default();
            b.bytes_in += c.bytes_in - in0;
            b.bytes_out += c.bytes_out - out0;
        }
        self.last = Some(now);
        out
    }
}

/// Every TCP connection's totals, or None where the OS gives none
pub fn read() -> Option<Vec<Conn>> {
    if cfg!(target_os = "macos") {
        let out = Command::new("nettop")
            .args([
                "-m",
                "tcp",
                "-L",
                "1",
                "-n",
                "-x",
                "-J",
                "bytes_in,bytes_out",
            ])
            .output()
            .ok()?;
        out.status
            .success()
            .then(|| parse_nettop(&String::from_utf8_lossy(&out.stdout)))
    } else if cfg!(target_os = "linux") {
        let out = Command::new("ss")
            .args(["-tinH", "state", "established"])
            .output()
            .ok()?;
        out.status
            .success()
            .then(|| parse_ss(&String::from_utf8_lossy(&out.stdout)))
    } else {
        None
    }
}

/// `tcp4 127.0.0.1:3000<->127.0.0.1:51234,812,4096,` (IPv6 as `::1.3000`);
/// process lines and listeners (no counters) are skipped
pub fn parse_nettop(text: &str) -> Vec<Conn> {
    text.lines()
        .filter_map(|line| {
            let rest = line
                .strip_prefix("tcp4 ")
                .map(|r| (r, ':'))
                .or_else(|| line.strip_prefix("tcp6 ").map(|r| (r, '.')));
            let (rest, sep) = rest?;
            let mut fields = rest.split(',');
            let key = fields.next()?;
            let bytes_in = fields.next()?.parse().ok()?;
            let bytes_out = fields.next()?.parse().ok()?;
            let (local, _remote) = key.split_once("<->")?;
            let local_port = local.rsplit_once(sep)?.1.parse().ok()?;
            Some(Conn {
                key: key.to_string(),
                local_port,
                bytes_in,
                bytes_out,
            })
        })
        .collect()
}

/// `ss -tinH state established`: a socket line (`0 0 127.0.0.1:3000
/// 127.0.0.1:51234`, IPv6 as `[::1]:3000`), then an indented line of
/// tcp_info with `bytes_received:` and `bytes_sent:` (or `bytes_acked:` on
/// older kernels)
pub fn parse_ss(text: &str) -> Vec<Conn> {
    let mut conns = Vec::new();
    let mut pending: Option<(String, u16)> = None;
    for line in text.lines() {
        if !line.starts_with(|c: char| c.is_whitespace()) {
            let cols: Vec<&str> = line.split_whitespace().collect();
            // With a state filter ss drops the State column: recv-q, send-q, local, peer
            pending = (cols.len() >= 4)
                .then(|| {
                    let local = cols[2];
                    let port = local.rsplit_once(':')?.1.parse().ok()?;
                    Some((format!("{local} {}", cols[3]), port))
                })
                .flatten();
            continue;
        }
        let Some((key, local_port)) = pending.take() else {
            continue;
        };
        let field = |name: &str| {
            line.split_whitespace()
                .find_map(|f| f.strip_prefix(name))
                .and_then(|v| v.parse::<u64>().ok())
        };
        conns.push(Conn {
            key,
            local_port,
            bytes_in: field("bytes_received:").unwrap_or(0),
            bytes_out: field("bytes_sent:")
                .or_else(|| field("bytes_acked:"))
                .unwrap_or(0),
        });
    }
    conns
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn(key: &str, port: u16, i: u64, o: u64) -> Conn {
        Conn {
            key: key.into(),
            local_port: port,
            bytes_in: i,
            bytes_out: o,
        }
    }

    #[test]
    fn nettop_lines() {
        let text = ",bytes_in,bytes_out,
node.4242,900,5000,
tcp4 *:3000<->*:*,,,
tcp4 127.0.0.1:3000<->127.0.0.1:51234,812,4096,
tcp6 ::1.3000<->::1.51240,88,904,
tcp6 fe80::1%lo0.5432<->fe80::1%lo0.60000,10,20,
";
        let conns = parse_nettop(text);
        assert_eq!(
            conns,
            vec![
                conn("127.0.0.1:3000<->127.0.0.1:51234", 3000, 812, 4096),
                conn("::1.3000<->::1.51240", 3000, 88, 904),
                conn("fe80::1%lo0.5432<->fe80::1%lo0.60000", 5432, 10, 20),
            ]
        );
    }

    #[test]
    fn ss_lines() {
        let text = "0      0      127.0.0.1:8765      127.0.0.1:41234
\t cubic wscale:7,7 rto:204 bytes_sent:4096 bytes_acked:4097 bytes_received:812 segs_out:5
0      0      [::1]:5432      [::1]:50000
\t cubic bytes_acked:20 bytes_received:10
0 0 10.0.0.2:22 10.0.0.1:50001
";
        let conns = parse_ss(text);
        assert_eq!(
            conns,
            vec![
                conn("127.0.0.1:8765 127.0.0.1:41234", 8765, 812, 4096),
                conn("[::1]:5432 [::1]:50000", 5432, 10, 20),
            ]
        );
    }

    #[test]
    fn meter_counts_what_happened_since_last_time() {
        let mut m = Meter::default();
        let ports = [3000];
        // Baseline: nothing counted yet
        assert!(
            m.update(&[conn("a", 3000, 1_000, 9_000)], &ports)
                .is_empty()
        );
        // `a` moved on, `b` is new and counts in full, the client side of a
        // loopback pair (local port 51234) is not a listening port
        let got = m.update(
            &[
                conn("a", 3000, 1_100, 9_500),
                conn("b", 3000, 50, 70),
                conn("c", 51234, 500, 500),
            ],
            &ports,
        );
        assert_eq!(
            got.get(&3000),
            Some(&Bytes {
                bytes_in: 150,
                bytes_out: 570
            })
        );
        assert_eq!(got.len(), 1);
        // A closed connection just drops out
        let got = m.update(&[conn("b", 3000, 50, 70)], &ports);
        assert_eq!(got.get(&3000), Some(&Bytes::default()));
    }
}
