# PortKiller v4 architecture

v3 shipped three separate apps (Swift, C#/WPF, Python/GTK) that each scanned
ports in their own way. v4 moves all of that logic into one Rust daemon, and
the apps become thin shells on top of it.

```
 macOS shell (SwiftUI) ─┐
 Windows shell (WinUI) ─┤
 Linux shell (GTK4)    ─┼── JSON-RPC 2.0 over a local socket ──▶  pkd
 pk CLI                ─┤                                          │
 editor extensions     ─┘                                          ├─ scan loop (adaptive 5–30 s, 1 s while comparing)
                                                                   ├─ inventory: services grouped by project
                                                                   ├─ SQLite: activity log + per-port samples
                                                                   ├─ automations (When / If / Then)
                                                                   └─ routes: cloudflared · tailscale · kubectl
```

## Crates

| crate | what it does |
|---|---|
| `portkiller-core` | Reads sockets straight from the OS: libproc on macOS, sock_diag netlink + `/proc` on Linux, IP Helper on Windows (through `netstat2`). Gets process details (ppid, cwd, user, start time, RSS, CPU) from `sysinfo`. Detects projects (git root, package.json, Cargo.toml, go.mod, pyproject) and Docker published ports and compose projects. Groups everything into services and diffs snapshots into events. Kills graceful, force or tree. Does no I/O policy of its own. |
| `portkiller-proto` | The wire contract: JSON-RPC envelopes, the method table, every payload type, the per-user socket endpoint and an async client. |
| `portkiller-store` | SQLite with versioned migrations. Holds the activity log, one resource sample per listening port per scan, bucketed history and retention. |
| `pkd` | The daemon. Runs the scan loop, the RPC server, kill resolution, compare, the automations engine and the route supervisor. |
| `pk` | The CLI. Talks to `pkd`. Falls back to in-process scanning for `pk`, `ls`, `kill` and `free` when the daemon is not running. |

## Protocol

The protocol is newline-delimited JSON-RPC 2.0:

- macOS: `~/Library/Application Support/PortKiller/pkd.sock`
- Linux: `~/.local/state/portkiller/pkd.sock`
- Windows: the named pipe `\\.\pipe\portkiller-<user>`

The socket is `0600`: only its own user can reach the daemon, because the
daemon can kill that user's processes.

The full method table is in `crates/portkiller-proto/src/methods.rs`. After
`subscribe`, the daemon pushes these notifications on the same connection:
`event`, `inventory`, `route` and `alert`.

```sh
echo '{"jsonrpc":"2.0","id":1,"method":"services.list"}' | nc -U ~/Library/Application\ Support/PortKiller/pkd.sock
```

## Key decisions

- **Services, not ports.** A row is something the developer started, such as
  `pnpm dev` or `yuva-db-1`, with its ports attached. Workers that also listen
  (vite + esbuild, gunicorn) fold into their parent. Container ports are
  claimed by the container, not by `com.docker.backend`.
- **History is always recorded.** Every scan writes a sample per port (7 days
  by default), so the detail page and `compare` are queries over data that
  already exists.
- **Compare is passive.** PortKiller never generates load. `compare.watch`
  samples the chosen ports every second while your own tools hit them.
- **One automation model.** v3's auto-kill, watched ports, per-type
  notifications and webhooks are all `When / If / Then` rules stored in
  `config.toml`.
- **Routes are supervised children.** cloudflared and `kubectl port-forward`
  run as children of `pkd`, which notices the "live" line in their output.
  Inbound forwards reconnect with backoff. Routes with an expiry stop
  themselves. Tailscale is configured with `--bg` and turned off again on stop.
- **One settings file.** Shells and the CLI read and write `config.toml`
  through `config.get` / `config.set`.

## What is left

See [V4_TODO.md](V4_TODO.md).
