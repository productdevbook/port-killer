# PortKiller

<p align="center">
  <img src="https://raw.githubusercontent.com/productdevbook/port-killer/refs/heads/main/platforms/macos/Resources/AppIcon.svg" alt="PortKiller Icon" width="128" height="128">
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-blue.svg" alt="License: MIT"></a>
  <a href="https://www.apple.com/macos/"><img src="https://img.shields.io/badge/macOS-15.0%2B-brightgreen" alt="macOS"></a>
  <a href="https://www.microsoft.com/windows"><img src="https://img.shields.io/badge/Windows-10%2B-0078D6" alt="Windows"></a>
  <a href="https://github.com/productdevbook/port-killer/releases"><img src="https://img.shields.io/github/v/release/productdevbook/port-killer" alt="GitHub Release"></a>
</p>

<p align="center">
See what is running on your ports, stop it, and share it.<br>
A small daemon, a CLI and native apps for macOS, Windows and Linux.
</p>

> **v4 is in alpha.** This branch replaces the three separate v3 apps with one
> Rust daemon (`pkd`) and CLI (`pk`) that every app talks to. The CLI is usable
> today; the apps still run on v3 while they move over.

## Install

**Homebrew** (macOS, Linux):

```bash
brew install productdevbook/tap/pk
pk daemon install        # start pkd at login
```

**Release archives** (macOS, Linux, Windows; arm64 and x86_64): download
`pk-<version>-<target>` from [Releases](https://github.com/productdevbook/port-killer/releases?q=pk-v),
put `pk` and `pkd` on your `PATH`, run `pk daemon install`. Shell completions
are in `completions/`, or print them with `pk completions <shell>`.

**From source:**

```bash
cargo install --locked --git https://github.com/productdevbook/port-killer pk pkd
```

`pk daemon install` registers a launchd agent on macOS, a systemd user unit on
Linux and a Task Scheduler logon task on Windows. Nothing needs root. Listing
and killing work without the daemon; history, automations and routes need it.

## Use

```console
$ pk
my-app  ~/code/my-app · main
PORT   SERVICE         RUNTIME             UP     MEM       CPU   CONNS
:3000  web — pnpm dev  node                2h 5m  412.0 MB  0.4%  3
:5432  my-app-db-1     docker postgres:17  2h 6m  88.1 MB   0.0%  1

$ pk kill :3000              # the service and its children
$ pk free 3000 -- pnpm dev   # clear the port, then start on it
$ pk stop my-app             # every service in a project
```

Rows are services, not ports: `pnpm dev` with its esbuild worker is one row,
and a container owns its ports instead of `com.docker.backend`.

| Command | |
|---|---|
| `pk`, `pk ls [--all]` | Services by project; every listening port |
| `pk kill`, `pk free`, `pk stop` | Stop by port, `pid:<n>`, `svc:<id>` or project |
| `pk ui` | Full-screen live view: services, ports, routes, activity |
| `pk events [-f]` | Activity log: what started, stopped, clashed, was killed |
| `pk history 3000 --since 6h` | CPU, memory and connections of a port over time |
| `pk compare 3000 3001 --for 2m` | Two running ports side by side while you load them; `--card card.svg` draws a share card |
| `pk expose 3000 [--for 30m]` | Public URL through a Cloudflare quick tunnel (`--via named\|tailscale\|funnel\|ngrok`, or `--provider NAME` from config) |
| `pk expose 3000 --via named --tunnel NAME --hostname app.example.com` | Your own domain through a named tunnel; the hostname's DNS record is created if it has none (an existing one is never changed) |
| `pk forward svc/api 8080:80` | Kubernetes service on localhost, reconnecting |
| `pk routes`, `pk unexpose <id>` | Tunnels and forwards; they survive a daemon restart |
| `pk machines`, `pk --host box …` | Other computers over SSH, macOS, Linux or Windows |
| `pk migrate` | Bring over v3 favorites, watched ports and auto-kill rules |
| `sudo pk helper install` | Optional privileged helper: ports of root and other users show their process (macOS, Linux), and on Linux a server that fails because its port is taken shows up in the activity log (`when = { on = "clash" }` in a rule); on Windows, run from an administrator terminal, it lets pkd count bytes per port |

Every command takes `--json`.

## Configure

One file for the daemon, the CLI and the apps: `config.toml` in
`~/.config/portkiller` (macOS, Linux; `$XDG_CONFIG_HOME` is honoured) or
`%APPDATA%\PortKiller` (Windows). `pk daemon status` prints the exact path.
`pkd` picks up edits within a couple of seconds; a file that doesn't parse is
logged and the running config is kept.

Automations are *when / if / then* rules:

```toml
favorites = [3000, 5432]

[[rules]]
id = "idle-storybook"
name = "Stop idle storybook"
when = { on = "every", minutes = 10 }
if = [
  { type = "process", contains = "storybook" },
  { type = "idle_for", minutes = 30 },
]
then = [{ do = "kill" }, { do = "notify" }]

[[rules]]
id = "api-down"
name = "Tell CI when :8080 goes away"
when = { on = "closed" }
if = [{ type = "port", from = 8080, to = 8080 }]
then = [{ do = "webhook", url = "https://example.com/hook" }]

[[machines]]
name = "build box"
ssh = "me@buildbox"   # key auth; the remote needs pk on its PATH
```

Triggers: `opened`, `closed`, `every`. Conditions: `port`, `process` (substring
or `*` glob), `project`, `runtime`, `uptime_over`, `idle_for`, `memory_over`.
Actions: `kill`, `notify`, `webhook`, `exec` (with `PK_PORT`, `PK_PID`,
`PK_EVENT` set), `stop_routes`.

Any other tunnel tool can be a provider. Describe how to run it and which
output line means it's live, then `pk expose 3000 --provider bore` (the apps
list it too):

```toml
[[providers]]
name = "bore"
command = ["bore", "local", "{port}", "--to", "bore.pub"]
live = "bore.pub:"    # default "https://"; the address is the first URL on that line, else the word containing this
```

`{free}` in a command becomes a free local port, for tools that listen themselves. [Inspectr](https://inspectr.dev) is built in: `pk expose 3000 --provider inspectr` proxies the port, records every request in Inspectr's app and prints its `in-spectr.dev` address.

## The apps

The v3 apps are still what the releases ship:

- **macOS:** `brew install --cask productdevbook/tap/portkiller`, or the `.dmg` from [Releases](https://github.com/productdevbook/port-killer/releases)
- **Windows:** the `.zip` from [Releases](https://github.com/productdevbook/port-killer/releases)

<p align="center">
  <img src=".github/assets/macos.png" alt="PortKiller macOS" width="800">
</p>

## How it fits together

`pkd` scans, keeps a week of history in SQLite, runs automations and
supervises tunnels and forwards. `pk` and the apps are clients speaking
JSON-RPC over a local socket (a named pipe on Windows). See
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

```
crates/
  portkiller-core   scanning, services, projects, kill
  portkiller-proto  the wire protocol and config types
  portkiller-store  SQLite history and activity log
  pkd               the daemon
  pk                the CLI
platforms/          the apps (macOS, Windows, Linux)
```

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for development setup.

## Sponsors

<p align="center">
  <a href="https://cdn.jsdelivr.net/gh/productdevbook/static/sponsors.svg">
    <img src='https://cdn.jsdelivr.net/gh/productdevbook/static/sponsors.svg'/>
  </a>
</p>

## License

MIT License - see [LICENSE](LICENSE).
