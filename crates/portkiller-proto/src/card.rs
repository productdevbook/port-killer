//! Share cards: a [`CompareReport`] drawn as a self-contained SVG
//!
//! Two layouts, both from the v4 design: a wide dark card (1200×675, link
//! previews) and a square light one (1080×1080, feeds). Every bar carries
//! its name and value as text, so the colors only repeat what the words say.

use crate::{CompareReport, CompareRow};
use std::fmt::Write;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Layout {
    /// 1200×675 on a dark surface
    #[default]
    Wide,
    /// 1080×1080 on a light surface
    Square,
}

/// At most this many services fit on one card
pub const MAX_ROWS: usize = 4;

struct Theme {
    w: f64,
    h: f64,
    pad: (f64, f64, f64),
    surface: &'static str,
    ink: &'static str,
    muted: &'static str,
    strong_muted: &'static str,
    rule: &'static str,
    series: [&'static str; MAX_ROWS],
    title: f64,
    vs: f64,
    swatch: f64,
    sub: f64,
    head: f64,
    note: f64,
    bar: f64,
    value: f64,
    foot: f64,
}

const WIDE: Theme = Theme {
    w: 1200.0,
    h: 675.0,
    pad: (56.0, 64.0, 44.0),
    surface: "#111113",
    ink: "#F4F4F5",
    muted: "#A1A1AA",
    strong_muted: "#71717A",
    rule: "rgba(255,255,255,0.10)",
    series: ["#3987E5", "#D95926", "#199E70", "#9B6BE0"],
    title: 52.0,
    vs: 36.0,
    swatch: 20.0,
    sub: 18.0,
    head: 20.0,
    note: 14.0,
    bar: 18.0,
    value: 18.0,
    foot: 15.0,
};

const SQUARE: Theme = Theme {
    w: 1080.0,
    h: 1080.0,
    pad: (72.0, 72.0, 56.0),
    surface: "#FAFAF8",
    ink: "#18181B",
    muted: "#52525B",
    strong_muted: "#71717A",
    rule: "#E4E4E1",
    series: ["#2A78D6", "#EB6834", "#1BAF7A", "#8A5BD6"],
    title: 64.0,
    vs: 42.0,
    swatch: 24.0,
    sub: 22.0,
    head: 26.0,
    note: 17.0,
    bar: 22.0,
    value: 22.0,
    foot: 17.0,
};

const SANS: &str = "Inter, -apple-system, 'Segoe UI', system-ui, sans-serif";
const MONO: &str = "'JetBrains Mono', ui-monospace, Menlo, Consolas, monospace";

struct Metric {
    title: &'static str,
    note: &'static str,
    values: Vec<f64>,
    labels: Vec<String>,
}

/// Draw the report. `footer` goes at the bottom right: versions, machine,
/// date. Fails on an empty report or one with more than [`MAX_ROWS`] rows.
pub fn render(report: &CompareReport, layout: Layout, footer: &str) -> Result<String, String> {
    let rows = &report.rows;
    if rows.is_empty() {
        return Err("nothing to draw: the report has no rows".into());
    }
    if rows.len() > MAX_ROWS {
        return Err(format!(
            "a card fits up to {MAX_ROWS} services, this report has {}",
            rows.len()
        ));
    }
    let t = match layout {
        Layout::Wide => &WIDE,
        Layout::Square => &SQUARE,
    };
    let names = names(rows);
    let metrics = metrics(rows);
    let (top, side, bottom) = t.pad;
    let inner = t.w - 2.0 * side;
    let mut s = String::new();
    let _ = write!(
        s,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}" font-family="{SANS}"><rect width="{w}" height="{h}" fill="{bg}"/>"#,
        w = t.w,
        h = t.h,
        bg = t.surface
    );

    // Title: the names, each behind its swatch, joined by "vs"; shrunk to fit
    let gap = t.swatch * 0.6;
    let vs_w = text_w("vs", t.vs, 0.5) + 2.0 * 18.0;
    let natural: f64 = names
        .iter()
        .map(|n| t.swatch + gap + text_w(n, t.title, 0.6))
        .sum::<f64>()
        + vs_w * (names.len() - 1) as f64;
    let k = (inner / natural).min(1.0);
    let base = top + t.title * 0.82 * k;
    let mut x = side;
    for (i, name) in names.iter().enumerate() {
        if i > 0 {
            let _ = write!(
                s,
                r#"<text x="{:.1}" y="{base:.1}" font-size="{:.1}" font-weight="500" fill="{}" text-anchor="middle">vs</text>"#,
                x + vs_w * k / 2.0,
                t.vs * k,
                t.strong_muted
            );
            x += vs_w * k;
        }
        let sw = t.swatch * k;
        let _ = write!(
            s,
            r#"<rect x="{x:.1}" y="{:.1}" width="{sw:.1}" height="{sw:.1}" rx="{:.1}" fill="{}"/>"#,
            base - t.title * 0.36 * k - sw / 2.0,
            sw / 4.0,
            t.series[i]
        );
        x += sw + gap * k;
        let _ = write!(
            s,
            r#"<text x="{x:.1}" y="{base:.1}" font-size="{:.1}" font-weight="800" letter-spacing="-0.02em" fill="{}">{}</text>"#,
            t.title * k,
            t.ink,
            esc(name)
        );
        x += text_w(name, t.title, 0.6) * k;
    }
    let sub_y = base + t.sub + 14.0;
    let ports: Vec<String> = rows.iter().map(|r| format!(":{}", r.port)).collect();
    let _ = write!(
        s,
        r#"<text y="{sub_y:.1}" font-size="{}" fill="{}"><tspan x="{side}">{} of passive sampling on </tspan><tspan font-family="{MONO}" fill="{}">{}</tspan><tspan>, same machine</tspan></text>"#,
        t.sub,
        t.muted,
        span(report.until.saturating_sub(report.since) / 1_000),
        t.ink,
        esc(&ports.join(" "))
    );

    // Footer first, so the metrics know where to stop
    let foot_rule = t.h - bottom - t.foot * 1.9 - 18.0;
    let foot_mid = foot_rule + 18.0 + t.foot * 0.95;
    let _ = write!(
        s,
        r#"<line x1="{side}" x2="{}" y1="{foot_rule:.1}" y2="{foot_rule:.1}" stroke="{}"/>"#,
        t.w - side,
        t.rule
    );
    let icon = t.foot * 1.9;
    let _ = write!(
        s,
        r##"<g transform="translate({side} {:.1})"><rect x="0.75" y="0.75" width="{a:.1}" height="{a:.1}" rx="{:.1}" fill="#1C1C1F" stroke="#FF6B6B" stroke-width="1.5"/><g transform="translate({:.1} {:.1}) scale({:.3})" fill="none" stroke-linecap="round" stroke-width="4.5"><path d="M30 8.6A16 16 0 1 1 18 8.6" stroke="#F4F4F5"/><path d="M24 4v14" stroke="#FF6B6B"/></g></g>"##,
        foot_mid - icon / 2.0,
        icon / 4.0,
        icon * 0.2,
        icon * 0.2,
        icon * 0.6 / 48.0,
        a = icon - 1.5,
    );
    let fy = foot_mid + t.foot * 0.35;
    let brand_x = side + icon + 12.0;
    let _ = write!(
        s,
        r#"<text x="{brand_x:.1}" y="{fy:.1}" font-size="{}" font-weight="700" fill="{}">PortKiller</text><text x="{:.1}" y="{fy:.1}" font-size="{}" font-family="{MONO}" fill="{}">pk compare</text><text x="{}" y="{fy:.1}" font-size="{}" fill="{}" text-anchor="end">{}</text>"#,
        t.foot,
        t.ink,
        brand_x + text_w("PortKiller", t.foot, 0.56) + 10.0,
        t.foot,
        t.muted,
        t.w - side,
        t.foot,
        t.muted,
        esc(footer)
    );

    // Metrics: a 2×2 grid on the wide card, one column on the square
    let area_top = sub_y + 36.0;
    let area_bottom = foot_rule - 28.0;
    let (cols, col_gap) = match layout {
        Layout::Wide => (2usize, 56.0),
        Layout::Square => (1, 0.0),
    };
    let per_col = metrics.len().div_ceil(cols);
    let col_w = (inner - col_gap * (cols - 1) as f64) / cols as f64;
    let row_h = (area_bottom - area_top) / per_col as f64;
    let bar_gap = t.bar * 0.5;
    let name_w = names
        .iter()
        .map(|n| text_w(n, t.value * 0.82, 0.58))
        .fold(t.value * 2.4, f64::max)
        .min(col_w * 0.3);
    let value_w = t.value * 6.2;
    for (i, m) in metrics.iter().enumerate() {
        let x0 = side + (i % cols) as f64 * (col_w + col_gap);
        let y0 = area_top + (i / cols) as f64 * row_h;
        let head_y = y0 + t.head * 0.8;
        let _ = write!(
            s,
            r#"<text x="{x0:.1}" y="{head_y:.1}" font-size="{}" font-weight="700" fill="{}">{}</text><text x="{:.1}" y="{head_y:.1}" font-size="{}" fill="{}" text-anchor="end">{}</text>"#,
            t.head,
            t.ink,
            m.title,
            x0 + col_w,
            t.note,
            t.muted,
            m.note
        );
        let max = m.values.iter().copied().fold(0.0, f64::max);
        let track_x = x0 + name_w + 12.0;
        let track_w = col_w - name_w - 12.0 - value_w - 12.0;
        for (j, v) in m.values.iter().enumerate() {
            let y = head_y + t.head * 0.5 + j as f64 * (t.bar + bar_gap);
            let mid = y + t.bar / 2.0;
            let frac = if max > 0.0 { v / max } else { 0.0 };
            let bw = (track_w * frac).max(4.0);
            let r = (t.bar * 0.28).min(bw / 2.0);
            let _ = write!(
                s,
                r#"<text x="{x0:.1}" y="{:.1}" font-size="{:.1}" font-weight="600" fill="{}">{}</text><path d="M{track_x:.1} {y:.1}h{:.1}a{r:.1} {r:.1} 0 0 1 {r:.1} {r:.1}v{:.1}a{r:.1} {r:.1} 0 0 1 -{r:.1} {r:.1}h-{:.1}z" fill="{}"/><text x="{:.1}" y="{:.1}" font-size="{}" font-weight="700" font-family="{MONO}" fill="{}" text-anchor="end">{}</text>"#,
                mid + t.value * 0.3,
                t.value * 0.82,
                t.muted,
                esc(&clip(&names[j], name_w, t.value * 0.82)),
                bw - r,
                t.bar - 2.0 * r,
                bw - r,
                t.series[j],
                x0 + col_w,
                mid + t.value * 0.35,
                t.value,
                t.ink,
                esc(&m.labels[j])
            );
        }
    }
    s.push_str("</svg>\n");
    Ok(s)
}

fn metrics(rows: &[CompareRow]) -> Vec<Metric> {
    let m = |title, note, f: &dyn Fn(&CompareRow) -> f64, label: &dyn Fn(f64) -> String| {
        let values: Vec<f64> = rows.iter().map(f).collect();
        Metric {
            title,
            note,
            labels: values.iter().map(|v| label(*v)).collect(),
            values,
        }
    };
    // Bars follow the printed figure: two "0.0%" never get different lengths
    let tenth = |v: f64| (v * 10.0).round() / 10.0;
    let pct = |v: f64| format!("{v:.1}%");
    vec![
        m(
            "CPU average",
            "lower is better",
            &|r| tenth(r.cpu_percent.avg),
            &pct,
        ),
        m(
            "CPU p95",
            "lower is better",
            &|r| tenth(r.cpu_percent.p95),
            &pct,
        ),
        m(
            "Memory peak",
            "lower is better",
            &|r| r.rss_bytes.max,
            &|v| bytes(v),
        ),
        m(
            "Connections peak",
            "most at once",
            &|r| r.connections.max.round(),
            &|v| format!("{v:.0}"),
        ),
    ]
}

/// What to call each row: its runtime when that tells them apart, else its
/// service or project, else its port
fn names(rows: &[CompareRow]) -> Vec<String> {
    let runtime = |r: &CompareRow| {
        serde_json::to_value(r.runtime)
            .ok()
            .and_then(|v| v.as_str().map(String::from))
            .filter(|s| s != "unknown")
    };
    let distinct = |v: &[Option<String>]| {
        v.iter().all(Option::is_some) && v.iter().enumerate().all(|(i, a)| !v[..i].contains(a))
    };
    let by_runtime: Vec<_> = rows.iter().map(runtime).collect();
    if distinct(&by_runtime) {
        return by_runtime.into_iter().flatten().collect();
    }
    let by_service: Vec<_> = rows
        .iter()
        .map(|r| r.service.clone().or_else(|| r.project.clone()))
        .collect();
    if distinct(&by_service) {
        return by_service.into_iter().flatten().collect();
    }
    rows.iter()
        .zip(by_service)
        .map(|(r, s)| match s {
            Some(s) => format!("{s} :{}", r.port),
            None => format!(":{}", r.port),
        })
        .collect()
}

/// Rough advance width; `em` is the average glyph width for the weight
fn text_w(s: &str, size: f64, em: f64) -> f64 {
    s.chars().count() as f64 * size * em
}

fn clip(s: &str, width: f64, size: f64) -> String {
    let fit = (width / (size * 0.58)).floor() as usize;
    if s.chars().count() <= fit {
        return s.to_string();
    }
    let mut out: String = s.chars().take(fit.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn bytes(v: f64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    match v {
        v if v >= 1024.0 * MB => format!("{:.1} GB", v / 1024.0 / MB),
        v if v >= 100.0 * MB => format!("{:.0} MB", v / MB),
        v if v >= MB => format!("{:.1} MB", v / MB),
        v => format!("{:.0} KB", v / 1024.0),
    }
}

fn span(secs: u64) -> String {
    match secs {
        s if s >= 3_600 => format!("{}h {}m", s / 3_600, s / 60 % 60),
        s if s >= 120 => format!("{} minutes", s / 60),
        s if s >= 60 => "1 minute".into(),
        s => format!("{s} seconds"),
    }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Stat;
    use portkiller_core::Runtime;

    fn row(port: u16, runtime: Runtime, service: Option<&str>, cpu: f64, mem: f64) -> CompareRow {
        let stat = |v: f64| Stat {
            min: v,
            avg: v,
            p95: v,
            max: v,
        };
        CompareRow {
            port,
            service: service.map(String::from),
            project: None,
            runtime,
            samples: 60,
            cpu_percent: stat(cpu),
            rss_bytes: stat(mem),
            connections: stat(10.0),
            restarts: 0,
            bytes_in: 0,
            bytes_out: 0,
        }
    }

    fn report(rows: Vec<CompareRow>) -> CompareReport {
        CompareReport {
            since: 0,
            until: 360_000,
            rows,
        }
    }

    #[test]
    fn names_prefer_runtime_then_service_then_port() {
        let r = vec![
            row(3000, Runtime::Node, Some("api"), 1.0, 1.0),
            row(3001, Runtime::Bun, Some("api"), 1.0, 1.0),
        ];
        assert_eq!(names(&r), ["node", "bun"]);
        let r = vec![
            row(3000, Runtime::Node, Some("web"), 1.0, 1.0),
            row(3001, Runtime::Node, Some("api"), 1.0, 1.0),
        ];
        assert_eq!(names(&r), ["web", "api"]);
        let r = vec![
            row(3000, Runtime::Node, Some("api"), 1.0, 1.0),
            row(3001, Runtime::Node, None, 1.0, 1.0),
        ];
        assert_eq!(names(&r), ["api :3000", ":3001"]);
    }

    #[test]
    fn renders_both_layouts() {
        let r = report(vec![
            row(3000, Runtime::Node, None, 31.0, 182.0 * 1048576.0),
            row(3001, Runtime::Bun, None, 22.0, 96.0 * 1048576.0),
            row(3002, Runtime::Go, Some("a<b"), 9.0, 0.0),
        ]);
        for layout in [Layout::Wide, Layout::Square] {
            let svg = render(&r, layout, "macOS · <arm64>").unwrap();
            assert!(svg.starts_with("<svg"));
            assert!(svg.contains("182 MB") && svg.contains("31.0%"));
            assert!(svg.contains("6 minutes"));
            assert!(svg.contains("&lt;arm64&gt;") && !svg.contains("<arm64>"));
        }
        assert!(render(&report(vec![]), Layout::Wide, "").is_err());
    }
}
