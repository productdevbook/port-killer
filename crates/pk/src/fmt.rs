//! Terminal output: aligned tables, sizes, durations

use std::io::IsTerminal;

pub struct Table {
    headers: Vec<&'static str>,
    rows: Vec<Vec<String>>,
}

impl Table {
    pub fn new(headers: &[&'static str]) -> Self {
        Self {
            headers: headers.to_vec(),
            rows: Vec::new(),
        }
    }

    pub fn row(&mut self, cells: Vec<String>) {
        self.rows.push(cells);
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn print(&self) {
        let mut widths: Vec<usize> = self.headers.iter().map(|h| h.len()).collect();
        for row in &self.rows {
            for (i, cell) in row.iter().enumerate() {
                widths[i] = widths[i].max(cell.chars().count());
            }
        }
        let line = |cells: Vec<String>| {
            let last = cells.len() - 1;
            let out: Vec<String> = cells
                .into_iter()
                .enumerate()
                .map(|(i, c)| {
                    if i == last {
                        c
                    } else {
                        format!("{c:<w$}", w = widths[i])
                    }
                })
                .collect();
            println!("{}", out.join("  ").trim_end());
        };
        line(self.headers.iter().map(|h| h.to_uppercase()).collect());
        for row in &self.rows {
            line(row.clone());
        }
    }
}

pub fn color() -> bool {
    std::env::var_os("NO_COLOR").is_none() && std::io::stdout().is_terminal()
}

fn paint(code: &str, s: &str) -> String {
    if color() {
        format!("\x1b[{code}m{s}\x1b[0m")
    } else {
        s.to_string()
    }
}

pub fn bold(s: &str) -> String {
    paint("1", s)
}

pub fn coral(s: &str) -> String {
    paint("38;2;255;107;107", s)
}

pub fn muted(s: &str) -> String {
    paint("2", s)
}

pub fn bytes(n: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = n as f64;
    let mut unit = 0;
    while v >= 1024.0 && unit < UNITS.len() - 1 {
        v /= 1024.0;
        unit += 1;
    }
    if unit <= 1 {
        format!("{v:.0} {}", UNITS[unit])
    } else {
        format!("{v:.1} {}", UNITS[unit])
    }
}

/// `3d 4h`, `2h 5m`, `41m`, `12s`
pub fn duration_s(secs: u64) -> String {
    let (d, h, m, s) = (secs / 86_400, secs / 3_600 % 24, secs / 60 % 60, secs % 60);
    match (d, h, m) {
        (d, h, _) if d > 0 => format!("{d}d {h}h"),
        (_, h, m) if h > 0 => format!("{h}h {m}m"),
        (_, _, m) if m > 0 => format!("{m}m"),
        _ => format!("{s}s"),
    }
}

pub fn uptime(started_at_s: u64) -> String {
    if started_at_s == 0 {
        return "—".into();
    }
    duration_s((portkiller_core::now_ms() / 1_000).saturating_sub(started_at_s))
}

/// Local wall-clock `HH:MM` for a unix ms timestamp
pub fn clock(ms: u64) -> String {
    let secs = (ms / 1_000) as i64 + local_offset_s();
    format!("{:02}:{:02}", secs / 3_600 % 24, secs / 60 % 60)
}

fn local_offset_s() -> i64 {
    // The CLI avoids a timezone database; `date +%z` is everywhere we run
    static OFFSET: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    *OFFSET.get_or_init(|| {
        let out = std::process::Command::new("date").arg("+%z").output();
        let text = out
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default();
        let (sign, rest) = match text.strip_prefix('-') {
            Some(r) => (-1, r),
            None => (1, text.trim_start_matches('+')),
        };
        let h: i64 = rest.get(..2).and_then(|s| s.parse().ok()).unwrap_or(0);
        let m: i64 = rest.get(2..4).and_then(|s| s.parse().ok()).unwrap_or(0);
        sign * (h * 3_600 + m * 60)
    })
}

/// Parse `90s`, `6m`, `2h`, `1d`, or a bare number of seconds
pub fn parse_duration(s: &str) -> Result<u64, String> {
    let s = s.trim();
    let (num, unit) = s.split_at(s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len()));
    let n: u64 = num.parse().map_err(|_| format!("bad duration `{s}`"))?;
    let mult = match unit {
        "" | "s" => 1_000,
        "m" => 60_000,
        "h" => 3_600_000,
        "d" => 86_400_000,
        _ => return Err(format!("bad duration unit in `{s}`, use s, m, h or d")),
    };
    Ok(n * mult)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations() {
        assert_eq!(parse_duration("6m"), Ok(360_000));
        assert_eq!(parse_duration("90"), Ok(90_000));
        assert!(parse_duration("6x").is_err());
        assert_eq!(duration_s(41 * 60), "41m");
        assert_eq!(duration_s(2 * 3_600 + 5 * 60), "2h 5m");
        assert_eq!(duration_s(12), "12s");
    }

    #[test]
    fn sizes() {
        assert_eq!(bytes(512), "512 B");
        assert_eq!(bytes(2_200_000_000), "2.0 GB");
    }
}
