# Changelog

## v4.0.0 (unreleased)

PortKiller is now a small background daemon, `pkd`, with a command line,
`pk`. Both run on macOS, Linux and Windows. The apps become views onto the
daemon, so the menu bar, the terminal and other machines all see the same
ports.

### New

- **`pkd`** keeps an inventory of every listening port, with its service,
  project and runtime. It records history and an activity log in SQLite, and
  serves all of it over JSON-RPC on a local socket (a named pipe on Windows).
  `pk daemon install` starts it at login through launchd, a systemd user
  unit or a Windows logon task. `--supervise` restarts it if it crashes.
- **`pk`** lists ports, services and system processes, and kills by port or
  name. `pk free 3000` clears a port before your dev server starts. `pk`,
  `pk ls`, `pk kill` and `pk free` work even without the daemon.
- **`pk ui`**: a live terminal view with Services, Ports, Routes and
  Activity tabs, a filter, stop with confirmation, and quick tunnels.
- **Routes**: `pk expose` shares a port through a Cloudflare quick or named
  tunnel, Tailscale serve or funnel, or ngrok. `pk forward` runs a
  `kubectl port-forward` that reconnects when it drops. Routes survive
  daemon restarts. A tunnel that never goes live fails with the provider's
  reason instead of hanging.
- **Automations** in `config.toml`: when a port opens or closes, or on a
  timer, and only for the ports, processes or uptimes you name, notify,
  kill, call a webhook or run a command. Edits to the file apply within a
  couple of seconds.
- **History and compare**: `pk history 3000` shows CPU, memory and
  connections over time. `pk compare 3000 3001 --for 2m` samples running
  ports side by side, as a table, Markdown, JSON or a share card
  (`--card card.svg`, wide dark or `--square` light).
- **Machines over SSH**: `pk --host box` runs any command on another machine.
  `[[machines]]` in the config adds machines to the inventory, live when the
  remote runs its own `pkd`. Windows hosts work too.
- **Clashes**: when `pk free` had to clear a port, the activity log records
  what held it.
- **`pk migrate`** brings v3 settings into `config.toml`: favorites, watched
  ports, auto-kill rules, refresh interval and Kubernetes forwards.
- Shell completions for bash, zsh, fish and PowerShell.
- Standalone `pk` and `pkd` binaries for macOS, Linux and Windows on arm64
  and x86_64, and a Homebrew formula (`brew install productdevbook/tap/pk`).

### Changed

- System processes are recognized by executable path and owner, not just by
  name, and are hidden unless you ask for them.
- Ephemeral ports that open and close within moments no longer flood the
  activity log.
