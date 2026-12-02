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
  tunnel, Tailscale serve or funnel, ngrok, Inspectr, or any tool you
  describe under `[[providers]]`. A named tunnel creates its hostname's DNS
  record when there is none. `pk forward` runs a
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
  what held it. On Linux with the helper, a server that fails to start
  because its port is taken shows up too, and rules can react to it.
- **Traffic per port**: bytes in and out next to CPU and memory, in
  `pk history`, `pk compare` and the apps' charts.
- **Privileged helper** (`sudo pk helper install`, optional): ports of root
  and other users show their process (macOS, Linux); on Windows it lets pkd
  count bytes per port.
- Ports on addresses named in the hosts file (kubefwd's `127.1.x.y`) show
  the name.
- **`pk migrate`** brings v3 settings into `config.toml`: favorites, watched
  ports, auto-kill rules, refresh interval and Kubernetes forwards.
- Shell completions for bash, zsh, fish and PowerShell.
- Standalone `pk` and `pkd` binaries for macOS, Linux and Windows on arm64
  and x86_64, and a Homebrew formula (`brew install productdevbook/tap/pk`).

### Changed

- macOS: the menu bar icon is the plug alone; the X over it read as
  disabled (#50). The app icon is unchanged.
- System processes are recognized by executable path and owner, not just by
  name, and are hidden unless you ask for them.
- Ephemeral ports that open and close within moments no longer flood the
  activity log.

### Fixed

- The apps stopped every Cloudflare quick tunnel and `kubectl port-forward`
  on the machine when they opened, quit or cleaned up, including ones started
  by hand, by other tools or by `pkd` (#131). They now stop only the
  processes they started.
- All three apps now follow the v4 design: shared light and dark color
  tokens, project cards, route chips (local / public / tailnet / cluster),
  status dot + word, monospace ports, activity badges. Windows drops v3's
  fixed dark theme and follows the Windows app theme; the tray flyout (Windows),
  menu bar popover (macOS) and tray menu (Linux) list services by project
  when pkd runs. Linux's GTK4 window gets a sidebar.
- macOS: the build no longer patches KeyboardShortcuts' sources when the
  toolchain's resource lookup already works from an app bundle (#37).
- macOS: the window grew each time the inspector opened and never shrank
  back (#128).
- `pkd` kept a record of every process that had ever held a port, so its
  memory grew with every dev server restart (#75).
