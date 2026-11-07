//! `pk ui`: a live terminal view of services, ports, routes and activity
//!
//! One connection subscribes to the daemon's notifications, another makes
//! calls. Actions run on a fresh connection in the background so a slow kill
//! never freezes the screen.

use crate::fmt::{bytes, clock, uptime};
use crate::{route_state, route_via, runtime_label};
use anyhow::{Context, Result};
use portkiller_core::{Event, EventKind, Inventory, KillMode, ProcessType};
use portkiller_proto::client::Client;
use portkiller_proto::{
    KillOutcome, KillParams, ListPorts, PortRow, Route, RouteId, RouteKind, RouteSpec, RouteState,
    Subscribe, Target, Topic, methods as m,
};
use ratatui::crossterm::event::{
    self, Event as Input, KeyCode, KeyEvent, KeyEventKind, KeyModifiers,
};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Cell, Paragraph, Row, Table, TableState};
use ratatui::{DefaultTerminal, Frame};
use serde_json::Value;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

const ACCENT: Color = Color::Rgb(255, 107, 107);
const REFRESH: Duration = Duration::from_secs(2);
const MAX_EVENTS: usize = 500;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tab {
    Services,
    Ports,
    Routes,
    Activity,
}

const TABS: [Tab; 4] = [Tab::Services, Tab::Ports, Tab::Routes, Tab::Activity];

impl Tab {
    fn title(self) -> &'static str {
        match self {
            Tab::Services => "Services",
            Tab::Ports => "Ports",
            Tab::Routes => "Routes",
            Tab::Activity => "Activity",
        }
    }

    fn index(self) -> usize {
        TABS.iter().position(|t| *t == self).unwrap_or(0)
    }
}

enum Msg {
    Key(KeyEvent),
    Inventory(Inventory),
    Route(Route),
    Event(Event),
    /// Result of a background action
    Done(Result<String, String>),
    Lost(String),
}

/// What the selected row lets you do
#[derive(Clone, Default, Debug, PartialEq)]
struct Item {
    key: String,
    cells: Vec<String>,
    dim: bool,
    kill: Option<(Target, String)>,
    port: Option<u16>,
    route: Option<String>,
    url: Option<String>,
}

enum Pending {
    Kill(Target, String, KillMode),
    Unexpose(String, String),
}

struct App {
    tab: Tab,
    inventory: Inventory,
    ports: Vec<PortRow>,
    routes: Vec<Route>,
    events: Vec<Event>,
    all: bool,
    filter: String,
    editing: bool,
    selected: [Option<String>; 4],
    table: TableState,
    pending: Option<Pending>,
    status: Option<(Result<String, String>, Instant)>,
    lost: Option<String>,
    quit: bool,
}

impl App {
    fn new() -> Self {
        Self {
            tab: Tab::Services,
            inventory: Inventory::default(),
            ports: Vec::new(),
            routes: Vec::new(),
            events: Vec::new(),
            all: false,
            filter: String::new(),
            editing: false,
            selected: Default::default(),
            table: TableState::default(),
            pending: None,
            status: None,
            lost: None,
            quit: false,
        }
    }

    // ---- rows -------------------------------------------------------------

    fn items(&self) -> Vec<Item> {
        let items = match self.tab {
            Tab::Services => self.service_items(),
            Tab::Ports => self.port_items(),
            Tab::Routes => self.route_items(),
            Tab::Activity => self.event_items(),
        };
        let needle = self.filter.to_lowercase();
        if needle.is_empty() {
            return items;
        }
        items
            .into_iter()
            .filter(|i| i.cells.iter().any(|c| c.to_lowercase().contains(&needle)))
            .collect()
    }

    fn service_items(&self) -> Vec<Item> {
        let inv = &self.inventory;
        let project_name = |s: &portkiller_core::Service| {
            s.project_id
                .as_deref()
                .and_then(|id| inv.project(id))
                .map(|p| p.name.clone())
        };
        let mut list: Vec<_> = inv
            .services
            .iter()
            .filter(|s| self.all || s.process_type != ProcessType::System)
            .collect();
        // Projects first, alphabetically; loose services last
        list.sort_by_key(|s| {
            let p = project_name(s);
            (p.is_none(), p, s.ports.first().copied())
        });
        list.into_iter()
            .map(|s| {
                let port = s.ports.first().copied();
                Item {
                    key: s.id.clone(),
                    cells: vec![
                        s.ports
                            .iter()
                            .map(|p| format!(":{p}"))
                            .collect::<Vec<_>>()
                            .join(" "),
                        s.name.clone(),
                        project_name(s).unwrap_or_default(),
                        runtime_label(s),
                        uptime(s.started_at),
                        if s.rss_bytes > 0 {
                            bytes(s.rss_bytes)
                        } else {
                            "—".into()
                        },
                        if s.pid.is_some() {
                            format!("{:.1}%", s.cpu_percent)
                        } else {
                            "—".into()
                        },
                    ],
                    dim: s.process_type == ProcessType::System,
                    kill: Some((Target::Service(s.id.clone()), s.name.clone())),
                    port,
                    url: port.map(|p| format!("http://localhost:{p}")),
                    ..Default::default()
                }
            })
            .collect()
    }

    fn port_items(&self) -> Vec<Item> {
        self.ports
            .iter()
            .map(|r| {
                let p = r.process.as_ref();
                let port = r.listener.port;
                let name = p.map(|p| p.name.clone()).unwrap_or_else(|| "—".into());
                Item {
                    key: format!("{port}/{}/{:?}", r.listener.address, r.listener.pid),
                    cells: vec![
                        format!(":{port}"),
                        // kubefwd and the like: the name says what the address doesn't
                        r.hosts
                            .first()
                            .cloned()
                            .unwrap_or_else(|| r.listener.address.to_string()),
                        r.listener
                            .pid
                            .map(|p| p.to_string())
                            .unwrap_or_else(|| "?".into()),
                        name.clone(),
                        r.service.clone().unwrap_or_default(),
                        r.project.clone().unwrap_or_default(),
                        p.map(|p| bytes(p.rss_bytes)).unwrap_or_default(),
                    ],
                    dim: r.listener.pid.is_none()
                        || p.is_some_and(|p| p.process_type == ProcessType::System),
                    kill: Some((Target::Port(port), format!(":{port} ({name})"))),
                    port: Some(port),
                    url: Some(format!(
                        "http://{}:{port}",
                        r.hosts.first().map_or("localhost", |h| h.as_str())
                    )),
                    ..Default::default()
                }
            })
            .collect()
    }

    fn route_items(&self) -> Vec<Item> {
        let mut routes = self.routes.clone();
        // Active ones on top, newest first within each group
        routes.sort_by_key(|r| (!is_active(&r.state), std::cmp::Reverse(r.started_at)));
        routes
            .iter()
            .map(|r| Item {
                key: r.id.clone(),
                cells: vec![
                    r.id.clone(),
                    format!(":{}", r.spec.local_port),
                    route_via(r),
                    r.address.clone().unwrap_or_else(|| "—".into()),
                    route_state(r),
                ],
                dim: !is_active(&r.state),
                route: is_active(&r.state).then(|| r.id.clone()),
                port: Some(r.spec.local_port),
                url: r.address.clone().map(|a| {
                    if a.contains("://") {
                        a
                    } else {
                        format!("http://{a}")
                    }
                }),
                ..Default::default()
            })
            .collect()
    }

    fn event_items(&self) -> Vec<Item> {
        self.events
            .iter()
            .map(|e| Item {
                key: e.id.to_string(),
                cells: vec![
                    clock(e.at),
                    kind_label(e.kind).into(),
                    e.text.clone(),
                    match &e.actor {
                        portkiller_core::Actor::System => "system".into(),
                        portkiller_core::Actor::User(c) => c.clone(),
                        portkiller_core::Actor::Automation(n) => format!("rule: {n}"),
                    },
                ],
                port: e.port,
                url: e.port.map(|p| format!("http://localhost:{p}")),
                ..Default::default()
            })
            .collect()
    }

    fn selected_item(&self, items: &[Item]) -> Option<Item> {
        self.table.selected().and_then(|i| items.get(i)).cloned()
    }

    /// Keep the selection on the same row across refreshes
    fn sync_selection(&mut self, items: &[Item]) {
        let slot = &self.selected[self.tab.index()];
        let index = slot
            .as_ref()
            .and_then(|k| items.iter().position(|i| &i.key == k))
            .or_else(|| {
                (!items.is_empty()).then(|| self.table.selected().unwrap_or(0).min(items.len() - 1))
            });
        self.table.select(index);
        self.selected[self.tab.index()] = index.map(|i| items[i].key.clone());
    }

    fn move_by(&mut self, delta: isize) {
        let items = self.items();
        if items.is_empty() {
            return;
        }
        let current = self.table.selected().unwrap_or(0) as isize;
        let next = (current + delta).clamp(0, items.len() as isize - 1) as usize;
        self.table.select(Some(next));
        self.selected[self.tab.index()] = Some(items[next].key.clone());
    }

    fn switch(&mut self, tab: Tab) {
        if self.tab != tab {
            self.tab = tab;
            self.filter.clear();
            self.table = TableState::default();
        }
    }

    fn say(&mut self, result: Result<String, String>) {
        self.status = Some((result, Instant::now()));
    }

    // ---- input ------------------------------------------------------------

    /// Handle a key; returns an action to run in the background
    fn key(&mut self, k: KeyEvent) -> Option<Action> {
        if k.kind != KeyEventKind::Press {
            return None;
        }
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl && k.code == KeyCode::Char('c') {
            self.quit = true;
            return None;
        }
        if self.editing {
            match k.code {
                KeyCode::Enter => self.editing = false,
                KeyCode::Esc => {
                    self.editing = false;
                    self.filter.clear();
                }
                KeyCode::Backspace => {
                    self.filter.pop();
                }
                KeyCode::Char(c) => self.filter.push(c),
                _ => {}
            }
            return None;
        }
        if let Some(pending) = self.pending.take() {
            if !matches!(
                k.code,
                KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Enter
            ) {
                self.say(Ok("Cancelled".into()));
                return None;
            }
            return Some(match pending {
                Pending::Kill(target, label, mode) => Action::Kill(target, label, mode),
                Pending::Unexpose(id, label) => Action::Unexpose(id, label),
            });
        }

        let items = self.items();
        let item = self.selected_item(&items);
        match k.code {
            KeyCode::Char('q') => self.quit = true,
            KeyCode::Esc => self.filter.clear(),
            KeyCode::Tab | KeyCode::Right => self.switch(TABS[(self.tab.index() + 1) % TABS.len()]),
            KeyCode::BackTab | KeyCode::Left => {
                self.switch(TABS[(self.tab.index() + TABS.len() - 1) % TABS.len()])
            }
            KeyCode::Char(c @ '1'..='4') => self.switch(TABS[c as usize - '1' as usize]),
            KeyCode::Down | KeyCode::Char('j') => self.move_by(1),
            KeyCode::Up | KeyCode::Char('k') => self.move_by(-1),
            KeyCode::PageDown => self.move_by(10),
            KeyCode::PageUp => self.move_by(-10),
            KeyCode::Home | KeyCode::Char('g') => self.move_by(isize::MIN / 2),
            KeyCode::End | KeyCode::Char('G') => self.move_by(isize::MAX / 2),
            KeyCode::Char('/') => self.editing = true,
            KeyCode::Char('a') if matches!(self.tab, Tab::Services | Tab::Ports) => {
                self.all = !self.all;
                self.say(Ok(if self.all {
                    "Showing system processes".into()
                } else {
                    "Hiding system processes".into()
                }));
                return Some(Action::Refresh);
            }
            KeyCode::Char('r') => return Some(Action::Refresh),
            KeyCode::Char('x' | 'X') | KeyCode::Delete if self.tab != Tab::Activity => {
                let force = k.code == KeyCode::Char('X');
                let item = item?;
                if let Some(id) = item.route {
                    let label =
                        format!("{id} ({})", item.cells.get(3).cloned().unwrap_or_default());
                    self.pending = Some(Pending::Unexpose(id, label));
                } else if let Some((target, label)) = item.kill {
                    let mode = if force {
                        KillMode::Force
                    } else {
                        KillMode::Graceful
                    };
                    self.pending = Some(Pending::Kill(target, label, mode));
                }
            }
            KeyCode::Char('e') if matches!(self.tab, Tab::Services | Tab::Ports) => {
                let port = item?.port?;
                self.say(Ok(format!("Opening a tunnel to :{port}…")));
                return Some(Action::Expose(port));
            }
            KeyCode::Char('o') | KeyCode::Enter => {
                let url = item?.url?;
                return Some(match open_url(&url) {
                    Ok(()) => Action::Say(Ok(format!("Opened {url}"))),
                    Err(e) => Action::Say(Err(format!("cannot open {url}: {e}"))),
                });
            }
            _ => {}
        }
        None
    }

    fn apply(&mut self, msg: Msg) -> Option<Action> {
        match msg {
            Msg::Key(k) => return self.key(k),
            Msg::Inventory(inv) => self.inventory = inv,
            Msg::Route(r) => {
                if r.state == RouteState::Live
                    && self
                        .routes
                        .iter()
                        .any(|old| old.id == r.id && old.state != RouteState::Live)
                {
                    let addr = r.address.clone().unwrap_or_default();
                    self.say(Ok(format!(":{} is live at {addr}", r.spec.local_port)));
                }
                match self.routes.iter_mut().find(|old| old.id == r.id) {
                    Some(old) => *old = r,
                    None => self.routes.push(r),
                }
            }
            Msg::Event(e) => {
                self.events.insert(0, e);
                self.events.truncate(MAX_EVENTS);
            }
            Msg::Done(result) => {
                self.say(result);
                return Some(Action::Refresh);
            }
            Msg::Lost(why) => self.lost = Some(why),
        }
        None
    }

    // ---- drawing ----------------------------------------------------------

    fn draw(&mut self, f: &mut Frame) {
        let [head, body, foot] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Min(0),
            Constraint::Length(1),
        ])
        .areas(f.area());

        let items = self.items();
        self.sync_selection(&items);
        self.draw_head(f, head);
        self.draw_body(f, body, &items);
        self.draw_foot(f, foot);
    }

    fn draw_head(&self, f: &mut Frame, area: Rect) {
        let services = self
            .inventory
            .services
            .iter()
            .filter(|s| self.all || s.process_type != ProcessType::System)
            .count();
        let live = self.routes.iter().filter(|r| is_active(&r.state)).count();
        let counts = [Some(services), Some(self.ports.len()), Some(live), None];
        let mut spans = vec![
            Span::styled(" pk ", Style::new().bg(ACCENT).fg(Color::Black).bold()),
            Span::raw(" "),
        ];
        for (i, tab) in TABS.iter().enumerate() {
            let label = match counts[i] {
                Some(n) => format!(" {} {} {n} ", i + 1, tab.title()),
                None => format!(" {} {} ", i + 1, tab.title()),
            };
            let style = if *tab == self.tab {
                Style::new()
                    .fg(ACCENT)
                    .bold()
                    .add_modifier(Modifier::REVERSED)
            } else {
                Style::new().dim()
            };
            spans.push(Span::styled(label, style));
            spans.push(Span::raw(" "));
        }
        f.render_widget(Line::from(spans), area);
    }

    fn draw_body(&mut self, f: &mut Frame, area: Rect, items: &[Item]) {
        if let Some(why) = &self.lost {
            let text = format!(
                "Lost the daemon: {why}\n\nStart it with `pk daemon start`, then reopen `pk ui`."
            );
            f.render_widget(
                Paragraph::new(text).fg(ACCENT),
                area.inner(ratatui::layout::Margin::new(2, 1)),
            );
            return;
        }
        let (headers, widths): (&[&str], Vec<Constraint>) = match self.tab {
            Tab::Services => (
                &["PORT", "SERVICE", "PROJECT", "RUNTIME", "UP", "MEM", "CPU"],
                vec![
                    Constraint::Length(13),
                    Constraint::Fill(3),
                    Constraint::Fill(2),
                    Constraint::Length(14),
                    Constraint::Length(7),
                    Constraint::Length(9),
                    Constraint::Length(6),
                ],
            ),
            Tab::Ports => (
                &[
                    "PORT", "ADDRESS", "PID", "PROCESS", "SERVICE", "PROJECT", "MEM",
                ],
                vec![
                    Constraint::Length(7),
                    Constraint::Length(16),
                    Constraint::Length(7),
                    Constraint::Fill(2),
                    Constraint::Fill(3),
                    Constraint::Fill(2),
                    Constraint::Length(9),
                ],
            ),
            Tab::Routes => (
                &["ID", "LOCAL", "VIA", "ADDRESS", "STATE"],
                vec![
                    Constraint::Length(9),
                    Constraint::Length(7),
                    Constraint::Length(17),
                    Constraint::Fill(4),
                    Constraint::Fill(2),
                ],
            ),
            Tab::Activity => (
                &["TIME", "KIND", "WHAT", "BY"],
                vec![
                    Constraint::Length(5),
                    Constraint::Length(5),
                    Constraint::Fill(1),
                    Constraint::Length(16),
                ],
            ),
        };
        if items.is_empty() {
            let text = if !self.filter.is_empty() {
                format!("Nothing matches “{}”. Esc clears the filter.", self.filter)
            } else {
                match self.tab {
                    Tab::Services | Tab::Ports => {
                        "Nothing is listening. Press a to include system processes.".into()
                    }
                    Tab::Routes => {
                        "No routes. Select a service and press e to share it through a tunnel."
                            .into()
                    }
                    Tab::Activity => "No activity yet.".into(),
                }
            };
            f.render_widget(
                Paragraph::new(text).dim(),
                area.inner(ratatui::layout::Margin::new(2, 1)),
            );
            return;
        }
        let rows = items.iter().map(|i| {
            let row = Row::new(i.cells.iter().map(|c| Cell::from(c.as_str())));
            if i.dim { row.dim() } else { row }
        });
        let table = Table::new(rows, widths)
            .header(Row::new(headers.iter().copied()).bold().dim())
            .column_spacing(2)
            .row_highlight_style(Style::new().fg(ACCENT).add_modifier(Modifier::REVERSED))
            .highlight_symbol("▌");
        f.render_stateful_widget(table, area, &mut self.table);
    }

    fn draw_foot(&self, f: &mut Frame, area: Rect) {
        let line = if self.editing {
            Line::from(vec![
                Span::styled(" / ", Style::new().fg(ACCENT).bold()),
                Span::raw(self.filter.clone()),
                Span::styled("▏", Style::new().fg(ACCENT)),
                Span::raw("   enter keep · esc clear").dim(),
            ])
        } else if let Some(p) = &self.pending {
            let q = match p {
                Pending::Kill(_, label, KillMode::Force) => format!(" Force stop {label}?"),
                Pending::Kill(_, label, KillMode::Graceful) => format!(" Stop {label}?"),
                Pending::Unexpose(_, label) => format!(" Stop route {label}?"),
            };
            Line::from(vec![
                Span::styled(q, Style::new().fg(ACCENT).bold()),
                Span::raw("  y yes · any other key no").dim(),
            ])
        } else if let Some((result, at)) = self
            .status
            .as_ref()
            .filter(|(_, at)| at.elapsed() < Duration::from_secs(6))
        {
            let _ = at;
            match result {
                Ok(text) => Line::from(format!(" {text}")),
                Err(text) => Line::from(Span::styled(format!(" {text}"), Style::new().fg(ACCENT))),
            }
        } else {
            let mut hints = vec!["↑↓ move", "/ filter"];
            match self.tab {
                Tab::Services | Tab::Ports => {
                    hints.extend(["x stop", "X force", "e expose", "o open", "a all"])
                }
                Tab::Routes => hints.extend(["x stop", "o open"]),
                Tab::Activity => hints.push("o open"),
            }
            hints.extend(["tab switch", "q quit"]);
            let mut text = format!(" {}", hints.join(" · "));
            if !self.filter.is_empty() {
                text = format!(" filter “{}” · esc clears ·{}", self.filter, text);
            }
            Line::from(text).dim()
        };
        f.render_widget(line, area);
    }
}

enum Action {
    Refresh,
    Kill(Target, String, KillMode),
    Expose(u16),
    Unexpose(String, String),
    Say(Result<String, String>),
}

fn is_active(state: &RouteState) -> bool {
    !matches!(
        state,
        RouteState::Stopped { .. } | RouteState::Failed { .. }
    )
}

fn kind_label(kind: EventKind) -> &'static str {
    match kind {
        EventKind::Opened => "OPEN",
        EventKind::Closed => "CLOSE",
        EventKind::Killed => "KILL",
        EventKind::Clash => "CLASH",
        EventKind::Rule => "RULE",
        EventKind::Route => "ROUTE",
    }
}

fn open_url(url: &str) -> std::io::Result<()> {
    let mut cmd = if cfg!(target_os = "macos") {
        std::process::Command::new("open")
    } else if cfg!(windows) {
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", "start", ""]);
        c
    } else {
        std::process::Command::new("xdg-open")
    };
    cmd.arg(url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
}

// ---- runtime --------------------------------------------------------------

pub async fn run() -> Result<()> {
    let mut calls = crate::daemon().await?;
    let mut sub = crate::daemon().await?;
    let _: bool = sub
        .call(
            m::SUBSCRIBE,
            Subscribe {
                topics: vec![Topic::Events, Topic::Inventory, Topic::Routes],
            },
        )
        .await?;

    let mut app = App::new();
    refresh(&mut calls, &mut app).await?;
    app.events = calls
        .call(
            m::EVENTS_LIST,
            portkiller_proto::EventsQuery {
                limit: Some(200),
                ..Default::default()
            },
        )
        .await?;

    let (tx, mut rx) = mpsc::unbounded_channel();
    {
        let tx = tx.clone();
        tokio::spawn(async move {
            loop {
                let msg = match sub.next_notification().await {
                    Ok(n) => match n.method.as_str() {
                        m::notify::EVENT => serde_json::from_value(n.params).ok().map(Msg::Event),
                        m::notify::INVENTORY => {
                            serde_json::from_value(n.params).ok().map(Msg::Inventory)
                        }
                        m::notify::ROUTE => serde_json::from_value(n.params).ok().map(Msg::Route),
                        _ => None,
                    },
                    Err(e) => {
                        let _ = tx.send(Msg::Lost(e.to_string()));
                        return;
                    }
                };
                if let Some(msg) = msg {
                    if tx.send(msg).is_err() {
                        return;
                    }
                }
            }
        });
    }
    {
        // crossterm's reader blocks; it lives on its own thread
        let tx = tx.clone();
        std::thread::spawn(move || {
            while let Ok(input) = event::read() {
                if let Input::Key(k) = input {
                    if tx.send(Msg::Key(k)).is_err() {
                        return;
                    }
                }
            }
        });
    }

    let mut terminal = ratatui::init();
    let result = event_loop(&mut terminal, &mut app, &mut calls, &mut rx, tx).await;
    ratatui::restore();
    result
}

async fn event_loop(
    terminal: &mut DefaultTerminal,
    app: &mut App,
    calls: &mut Client,
    rx: &mut mpsc::UnboundedReceiver<Msg>,
    tx: mpsc::UnboundedSender<Msg>,
) -> Result<()> {
    let mut tick = tokio::time::interval(REFRESH);
    loop {
        terminal.draw(|f| app.draw(f))?;
        let action = tokio::select! {
            msg = rx.recv() => match msg {
                Some(msg) => app.apply(msg),
                None => return Ok(()),
            },
            _ = tick.tick() => Some(Action::Refresh),
        };
        if app.quit {
            return Ok(());
        }
        match action {
            None => {}
            Some(Action::Refresh) => {
                if app.lost.is_none() {
                    if let Err(e) = refresh(calls, app).await {
                        app.lost = Some(format!("{e:#}"));
                    }
                }
            }
            Some(Action::Say(result)) => app.say(result),
            Some(action) => {
                let tx = tx.clone();
                tokio::spawn(async move {
                    let _ = tx.send(Msg::Done(perform(action).await));
                });
            }
        }
    }
}

async fn refresh(c: &mut Client, app: &mut App) -> Result<()> {
    app.inventory = c.call(m::SERVICES_LIST, Value::Null).await?;
    app.ports = c.call(m::PORTS_LIST, ListPorts { all: app.all }).await?;
    app.routes = c.call(m::ROUTES_LIST, Value::Null).await?;
    Ok(())
}

async fn perform(action: Action) -> Result<String, String> {
    let run = async {
        let mut c = crate::daemon().await?;
        Ok::<_, anyhow::Error>(match action {
            Action::Kill(target, label, mode) => {
                let outcome: KillOutcome = c
                    .call(
                        m::KILL,
                        KillParams {
                            target,
                            mode,
                            tree: true,
                            client: Some("pk ui".into()),
                            clash_for: None,
                        },
                    )
                    .await?;
                if let Some(f) = outcome.failed.first() {
                    anyhow::bail!("{label}: {}", f.error);
                }
                format!("Stopped {label}")
            }
            Action::Expose(port) => {
                let route: Route = c
                    .call(
                        m::ROUTES_START,
                        RouteSpec {
                            kind: RouteKind::CloudflareQuick,
                            local_port: port,
                            expires_in_ms: None,
                        },
                    )
                    .await
                    .context("cannot start a tunnel")?;
                format!(
                    "{} starting for :{port}; it shows up under Routes",
                    route.id
                )
            }
            Action::Unexpose(id, label) => {
                let _: Route = c.call(m::ROUTES_STOP, RouteId { id }).await?;
                format!("Stopped route {label}")
            }
            Action::Refresh | Action::Say(_) => String::new(),
        })
    };
    run.await.map_err(|e| format!("{e:#}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use portkiller_core::{Actor, Runtime, Service, ServiceSource, now_ms};
    use ratatui::backend::TestBackend;

    fn service(id: &str, name: &str, port: u16, system: bool) -> Service {
        Service {
            id: id.into(),
            name: name.into(),
            source: ServiceSource::Process,
            project_id: None,
            runtime: Runtime::Unknown,
            process_type: if system {
                ProcessType::System
            } else {
                ProcessType::Development
            },
            pid: Some(1000 + u32::from(port % 100)),
            ports: vec![port],
            started_at: 0,
            rss_bytes: 0,
            cpu_percent: 0.0,
            connections: 0,
        }
    }

    fn app() -> App {
        let mut app = App::new();
        app.inventory.services = vec![
            service("pid:1", "web — pnpm dev", 3000, false),
            service("pid:2", "api", 8080, false),
            service("pid:3", "sshd", 22, true),
        ];
        app
    }

    fn press(app: &mut App, code: KeyCode) -> Option<Action> {
        app.key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    #[test]
    fn hides_system_services_until_asked() {
        let mut app = app();
        assert_eq!(app.items().len(), 2);
        press(&mut app, KeyCode::Char('a'));
        assert_eq!(app.items().len(), 3);
    }

    #[test]
    fn filter_narrows_rows() {
        let mut app = app();
        for c in "/pnpm".chars() {
            press(&mut app, KeyCode::Char(c));
        }
        press(&mut app, KeyCode::Enter);
        let items = app.items();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].key, "pid:1");
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.items().len(), 2);
    }

    #[test]
    fn stop_asks_first_and_targets_the_selected_service() {
        let mut app = app();
        let items = app.items();
        app.sync_selection(&items);
        press(&mut app, KeyCode::Down);
        assert!(press(&mut app, KeyCode::Char('x')).is_none());
        match press(&mut app, KeyCode::Char('y')) {
            Some(Action::Kill(Target::Service(id), _, KillMode::Graceful)) => {
                assert_eq!(id, "pid:2")
            }
            _ => panic!("expected a kill of the second service"),
        }
        // Anything but y cancels
        press(&mut app, KeyCode::Char('X'));
        assert!(press(&mut app, KeyCode::Char('n')).is_none());
        assert!(app.pending.is_none());
    }

    #[test]
    fn selection_follows_the_row_across_refreshes() {
        let mut app = app();
        let items = app.items();
        app.sync_selection(&items);
        press(&mut app, KeyCode::Down);
        assert_eq!(app.selected[0].as_deref(), Some("pid:2"));
        // A new service sorts in front of it
        app.inventory
            .services
            .insert(0, service("pid:9", "docs", 1000, false));
        let items = app.items();
        app.sync_selection(&items);
        assert_eq!(items[app.table.selected().unwrap()].key, "pid:2");
    }

    #[test]
    fn renders_tabs_rows_and_events() {
        let mut app = app();
        let mut e = Event::new(EventKind::Opened, ":3000 node started", Actor::System);
        e.id = 1;
        app.apply(Msg::Event(e));
        let mut terminal = ratatui::Terminal::new(TestBackend::new(100, 8)).unwrap();
        terminal.draw(|f| app.draw(f)).unwrap();
        let screen = format!("{:?}", terminal.backend().buffer());
        assert!(screen.contains("1 Services 2"));
        assert!(screen.contains("web — pnpm dev"));
        assert!(!screen.contains("sshd"));

        press(&mut app, KeyCode::Char('4'));
        terminal.draw(|f| app.draw(f)).unwrap();
        let screen = format!("{:?}", terminal.backend().buffer());
        assert!(screen.contains(":3000 node started"));
    }

    #[test]
    fn route_goes_live_message() {
        let mut app = app();
        let mut r = Route {
            id: "route-1".into(),
            spec: RouteSpec {
                kind: RouteKind::CloudflareQuick,
                local_port: 3000,
                expires_in_ms: None,
            },
            direction: portkiller_proto::Direction::Outbound,
            state: RouteState::Starting,
            address: None,
            started_at: now_ms(),
            expires_at: None,
            pid: None,
        };
        app.apply(Msg::Route(r.clone()));
        r.state = RouteState::Live;
        r.address = Some("https://a.trycloudflare.com".into());
        app.apply(Msg::Route(r));
        let (msg, _) = app.status.clone().unwrap();
        assert_eq!(
            msg,
            Ok(":3000 is live at https://a.trycloudflare.com".into())
        );
    }
}
