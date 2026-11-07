# v4: what is left

Status as of 2026-11-02, branch `v4`. Done: the Rust workspace (`portkiller-core`,
`portkiller-proto`, `portkiller-store`, `pkd`, `pk`); see [ARCHITECTURE.md](ARCHITECTURE.md).
Designs for everything below are on the v4 Design canvas.

## Verify

- [x] `pkd` on Windows: clippy, all tests and the daemon/CLI smoke test (named pipe, list, compare, kill, free, events) pass on Windows 11 ARM64 (UTM VM)
- [x] Windows: SERVICE column showed the parent (`wininit.exe`) for system services like `sshd.exe`; system supervisors no longer absorb their children
- [x] Linux: clippy, all tests and the daemon/CLI smoke test pass on Ubuntu 26.04 ARM64 (UTM VM). Root-owned sockets show `pid: None` as expected
- [x] Cloudflare quick tunnel against the real `cloudflared` 2026.10.7 (Linux VM): expose, unexpose, cleanup on daemon stop. The URL is printed ~20 s before its DNS exists and an early click poisons the OS resolver cache, so quick routes now stay `starting` until the URL answers (probed through DoH)
- [x] `cloudflared`'s own metrics port (`:20241`) showed up as an `opened` event; side ports of route processes are now left out of the activity log
- [ ] Routes against the real tools: `cloudflared` named, `tailscale serve/funnel --bg` (and that `--https=443 off` undoes it), `kubectl port-forward` reconnect
- [x] Automations end to end (Linux VM): `opened` + port range → `exec` (PK_PORT/PK_PID/PK_EVENT) and webhook; `every 1` + `idle_for 1` stopped only the idle port after ~2 min, the busy one stayed; a failing `exec` is logged as `failed: … exit status: 3`
- [x] Automations: the `process` condition saw the raw process name on `opened`/`closed` (`python3`) but the service name on `every` (`http.server`); it now matches either

## Known issues

- [x] Event noise: throwaway listeners on ephemeral ports (32768+, seen with bun) flooded the activity log. `opened` for those ports now waits one scan; if the listener is gone by then neither event is logged. Linux VM: 4 open/close pairs in 50 s before, 0 after; a long-lived :51000 still shows
- [ ] `connections` is a point-in-time count; short-lived HTTP connections are missed. Needs per-port traffic (nettop on macOS, eBPF on Linux, ETW on Windows)
- [x] `pk` printed clock times in UTC on Windows (`date +%z` fallback); now uses the system time zone via `jiff`, DST-correct
- [x] Sockets of other users and root show `pid: None` — fixed by the privileged helper (below) when it's installed
- [x] `ports.list` system detection: OS binaries by path (`/System`, `/usr/libexec`, `/usr/sbin`, `/sbin`, systemd dirs, `C:\Windows`) and processes of other accounts (root, SYSTEM, LOCAL SERVICE) count as system unless the name says web server / database / dev tool; name matching no longer looks at the command line (a `design-system` folder is not the OS). Checked on all three

## Daemon

- [x] Run at login via `pk daemon install`: launchd agent (macOS), systemd user unit (Linux), Task Scheduler logon task (Windows). Verified on all three: install, `stop` stays stopped, crash restart (launchd, systemd), reinstall, uninstall; release `pkd.exe` runs without a console window
- [x] Shells run `pk migrate` (or its logic) once on first launch: rather than once, every app syncs on connect and after each edit
  - [x] macOS: the app runs its bundled `pk migrate --sync` on every connect and after every edit to favorites, watched ports, auto-kill rules, refresh interval or hide-system. `--sync` makes config.toml match the app (removals too, `v3-…` rules only; hand-written rules untouched; forwards skipped). Once synced the app stops running its own watched-port and auto-kill checks, so nothing fires twice and they keep working with the app closed. Tested live: adding and removing a watched port in the app's defaults adds and removes the rules in an isolated pkd
  - [x] Windows: saving settings.json and every (re)connect run the bundled `pk migrate --sync`; the app stops its own watched-port notifications once synced. Tested on the VM: app start puts the favorite and the watched-port rule into config.toml
  - [x] Linux: saving config.json and every (re)connect sync favorites and hide-system (the tray has no watched ports or auto-kill). Tested on the VM: adding and removing a favorite follows into config.toml
- [x] Shells call the same install on first run
  - [x] macOS: the app registers its bundled `pkd` with `SMAppService.agent` (`Contents/Library/LaunchAgents/com.portkiller.app.pkd.plist`) unless a daemon already answers; Settings → General → "Background daemon" turns it off (unregisters, stops `pkd`). Tested: registers and starts, off stops and unregisters, on again restarts
  - [x] Windows: the WPF app runs its bundled `pk daemon install` (logon task) unless `pkd` answers; `RunDaemon: false` in settings.json uninstalls. Tested on the VM: app start → task installed, `pkd` running from the app folder
  - [x] Linux: the tray runs the bundled `pk daemon install` (systemd user unit) in the background; from an AppImage it first copies `pk`/`pkd` to `~/.local/share/portkiller/bin`, since the mount path changes every run. Tested on the VM
- [x] Windows: the logon task is registered from XML (no 72 h run limit, logs to `%LOCALAPPDATA%\PortKiller\pkd.log` via `pkd --log-file`)
- [x] Windows: a crashed `pkd` was not restarted (Task Scheduler only retries launch failures). The task now runs `pkd --supervise`, which restarts the daemon on a non-zero exit with backoff and exits with it on `pk daemon stop`. Verified: kill → back in ~3 s, stop stays stopped, uninstall leaves no process
- [x] Privileged helper for root / other-user processes (macOS, Linux): `pkd --helper` runs as root under launchd / systemd and answers one thing on a 0666 socket: a snapshot taken with root's view. It never kills and takes no input. `pkd` asks it only when a scan has listeners without an owner and fills them in (`Snapshot::fill_owners`); the diff treats an owner coming to light as the same socket, not a close and an open. `sudo pk helper install|uninstall|status` copies `pkd` to a root-owned path first (a root service must not run a user-writable file), writes the unit (systemd hardening: `ProtectSystem=strict`, `NoNewPrivileges`). macOS Settings has an "Install Helper" button that runs it behind the administrator prompt. Linux VM: 7 listeners without an owner before, 0 after (sshd, cupsd, systemd-resolved named), no stray events, refused without root, uninstall leaves nothing. macOS: unit-tested, not installed here (needs your password)
- [ ] Windows: the same helper as an elevated service
- [x] Machines, agentless: `[[machines]]` in config.toml, `machines.list` runs `pk services --json` on each over SSH in parallel (15 s timeout, errors per machine); `pk machines` table; `pk --host <ssh> <any command>` runs it there with the terminal attached. Verified on the Linux VM (reachable + unreachable host, remote `ls` and `free`)
- [x] Machines: Windows remotes. One probe (`echo %OS% $env:OS`) tells sh, cmd and PowerShell apart; arguments travel as one hex token (`pk --remote-argv`) so no shell, and not PowerShell 5.1's native-argument mangling, re-parses them. Verified Linux → Windows (PowerShell and cmd) and → Linux with quotes, `%` and `$` in the arguments
- [x] Machines with their own `pkd`: a long-lived `ssh <host> pk bridge` (stdio relay to the remote socket or named pipe; `ssh -L` cannot forward Windows pipes) carries JSON-RPC, pkd subscribes to the remote inventory, `machines.list` answers from that cache (`live`), shells get `machine` notifications (`Topic::Machines`). No remote pkd or no network: polled `pk services --json` cached every ≤30 s, so the list never waits on ssh. Reconnects with backoff; ServerAlive keeps dead links from hanging. Tested Linux → Linux and Linux → Windows, including remote pkd stop/start
- [ ] Per-port traffic bytes (see above), feeding the detail page and compare
- [x] Clash events from `pk free`: `KillParams.clash_for` logs `:3000 was taken; freed it for `pnpm dev`` next to the kill (nothing when the port was already free)
- [ ] Clash detection without `pk free`: blocked on process-exec events. A dev server that hits EADDRINUSE never listens and exits in well under a second, so a socket scan (1–30 s) can't see it; polling every process fast enough is too costly, and a short-lived process in the same project is as often a test runner as a clash. Needs Endpoint Security (macOS, entitlement), the proc connector (Linux, root) or ETW (Windows), so it goes with the privileged helper
- [x] `closed` raced ahead of `killed` for ports PortKiller itself stopped; such `closed` events are now dropped
- [x] ngrok provider: `pk expose 3000 --via ngrok [--hostname static.domain]` runs `ngrok http --log stdout --log-format json`, live on the `started tunnel` line, failure reason from the JSON `err`. Outbound tunnels not live within 90 s now fail with what they last said (ngrok retries forever), and each distinct reason lands in the activity log while starting. Failure paths tested against real ngrok 3.39 (no authtoken, no DNS); the live path needs an account
- [x] Community provider plugins: `[[providers]]` in config.toml (`name`, `command` with `{port}`, `live` marker) runs any tunnel tool as a supervised route (`via: custom`, resolved when started so a restored route runs the same command). `pk expose 3000 --provider NAME`; the macOS Expose sheet lists them; an unknown name is a clear error. Tested with a stub tool through `pkd` (live, address, events, stop) and in unit tests
- [ ] Inspectr as a built-in provider: can be a `[[providers]]` entry today; a built-in needs its CLI flags and "live" line confirmed (its docs site was unreachable from here and it isn't installed)
- [x] Persist routes across daemon restarts: running routes live in the store's `routes` table and come back on start (remaining expiry kept); a crash's orphaned cloudflared/kubectl is stopped first by saved PID + executable name; explicit stop, failure or expiry forgets them. Tested on Linux and Windows (graceful stop, `kill -9`, expiry, unexpose)
- [x] UniFFI bindings: not needed. The three apps talk to `pkd` over JSON-RPC and never link the Rust crates; their wire types (`PKD*` in Swift, `PkdClient` in C#, `pkd.py`) are tested against what `pkd` really sends. Bindings would only add a second way in

## CLI

- [x] `pk ui` (TUI, ratatui): tabs Services / Ports / Routes / Activity, live through `subscribe`; `/` filter, `x`/`X` stop with confirm, `e` quick tunnel, `o` open, `a` system processes; selection sticks to its row across refreshes. Tested on macOS, Linux and over `pk --host` to Windows
- [x] `pk daemon install / uninstall` (login item)
- [x] `pk … | head` panicked on the closed pipe; SIGPIPE is back to default
- [x] Shell completions via `clap_complete`: `pk completions zsh|bash|fish|powershell|elvish`
- [x] Ship the completion files in the Homebrew formula / release archives: each archive has `completions/` written by its own `pk`; the formula installs bash/zsh/fish
- [x] `pk compare` redraws the table every second while sampling (stderr, erased at the end; stdout only gets the final table)
- [x] Install paths: `brew install productdevbook/tap/pk`; `cargo install --locked --git https://github.com/productdevbook/port-killer pk pkd` (checked with `--path`); release archives

## Shells

- [x] macOS: move the SwiftUI app onto `pkd` (window = All ports / Services / Routes / Automations / Activity / Settings, detail page, compare + share card). The menu-bar popover stays the quick port list; Services lives in the window
  - [x] Step 1: `PKDClient` (JSON-RPC over the Unix socket, same path rules as `pkd`) and `DaemonPortScanner` behind `PortScannerProtocol`: ports and kills go through `pkd` when it runs (kills land in the activity log as "menu bar"), the in-app scanner otherwise. Swift tests decode real `ports.list` output and kill through a live `pkd`
  - [x] Live updates: `PKDSubscription` listens to `events` and refreshes at once; polling drops to a 15 s safety net while it is attached
  - [x] Windows and Linux apps: `PkdClient` (named pipe) / `src/pkd.py` (Unix socket) behind the existing scanner and killer, falling back to in-process scanning. Tested against real `pkd` on both VMs: ports listed, kills land in the activity log as "tray"
  - [x] A kill `pkd` received is never redone locally: only "could not connect" falls back; a timeout after sending counts as failed (kill waits up to 15 s, graceful takes up to 2.5 s per process)
  - [x] Activity page: sidebar entry (shown once `pkd` answers) listing `events.list`, newest first, reloaded on every pushed event; filter by kind (ports / kills / automations / routes) or text; who caused it ("via menu bar", "rule …"). Swift tests decode the wire shape and find a live kill credited to "menu bar"
  - [x] Quick tunnels go through `pkd` (`routes.start cloudflare_quick`) when it runs, so they outlive the app; the Cloudflare page follows `route` notifications and also lists tunnels started by `pk expose`. Quitting the app leaves them running; "Stop" stops the route. Fixed: the app's startup `pkill -f cloudflared.*tunnel.*--url` also killed `pkd`'s tunnels, now it matches only its own command line. Live Swift test against `pkd` with a stub `cloudflared`
  - [x] Services page: `services.list` grouped by project (name, branch, root), each service with its ports, memory, uptime; Stop stops the service's tree (or container), Stop All the project, both through `pkd` (`kill` target `service` / `project`). Live Swift test stops a service
  - [x] Routes page: every `pkd` route (Cloudflare, Tailscale, ngrok, kubectl) with state, address (link / copy), error; Stop; "Expose Port" sheet starts an outbound route. Follows `route` notifications. A missing provider shows `pkd`'s error ("`ngrok` is not installed…")
  - [x] Automations page: every `pkd` rule with a one-line summary ("When a port opens · port 3000 → notify"), on/off switch, edit / delete / new in a form (trigger, port range, process, project, idle / uptime / memory, notify / kill / webhook / command). Rules the app made from its settings (`v3-…`) are marked and edited in Settings. `PKDRule` mirrors the Rust types in full, so rules round-trip unchanged (tested against `pkd`)
  - [x] Port detail: last hour of CPU, memory and connections from `history.get` (one point a minute, axis from zero with a floor so idle noise stays flat, hover readout)
  - [x] Compare: "Compare…" on the Services page picks 2–8 ports and a duration, runs `compare.watch`, shows CPU avg / p95, memory and connection peaks, and saves a wide or square share card through the bundled `pk card`. Live test: two servers compared, report round-trips, card drawn
  - [x] Kubernetes forwards stay in the app for now: its manager has direct-exec mode (`kubectl exec` + socat, for many parallel connections), a local proxy port and per-forward kubeconfig, none of which `pkd`'s `kubectl` route has. Moving them means giving the route those first
- [x] macOS v3 bugs to not carry over: Kill All ignoring filters, Force Kill calling normal kill, unwired ⌘R/T/K, "Show Window" opening a missing sponsors window, no UI for `refreshInterval`, duplicated K8s UI, ~530 raw spacing / ~160 raw colors bypassing tokens
  - [x] Fixed in the current app: Kill All acts on the visible list (filters, search, hidden system processes) and each process once, in the window and the menu bar; Force Kill sends SIGKILL; the menu bar's ⌘ labels (R, T, K, O, ',', Q) now work as keys. Swift tests cover both kill paths
  - [x] `refreshInterval` has a picker in Settings → General
  - [x] Duplicated K8s UI: the separate "Port Forwarder" window (its own tabs, card list and settings) is gone; ⇧⌘K opens the Kubernetes page in the main window, and its notification switch moved into Settings → Port Forwarding. Settings' sponsors button opened a window id that doesn't exist; it now shows the Sponsors page
  - [x] Raw spacing / colors: 359 on-scale literals (2/4/6/8/12/16/24 in `spacing:` and `.padding`) now use `Spacing`; 96 raw colors and 30 `Color(nsColor:)` bridges now use `Theme.Colors` roles (new: `info`, `watched`, `sponsor`, `neutral`). Same colors, so nothing looks different. What stays raw is `0` and off-scale values (10, 20, 32…), which would move things if snapped. "Show Window" now opens the Sponsors page in the main window (`SponsorsPageView` exists); not seen failing
- [ ] Windows: WinUI shell on `pkd` (current app is WPF/.NET 9 and already on `pkd`; the Windows README now says WPF instead of WinUI 3)
- [ ] Linux: GTK4 / tray shell on `pkd`, replacing the Python GTK3 scanner
- [x] Migration of v3 preferences: `pk migrate [--dry-run] [--from FILE]` reads the macOS app (`defaults export com.portkiller.app`), `%LOCALAPPDATA%\PortKiller\settings.json`, `~/.config/port-killer/config.json`. Favorites → `favorites`, watched ports → opened/closed notify rules, auto-kill → `every 1m` + process glob + uptime → kill (+ notify), refresh interval and hide-system → `[scan]`, Kubernetes forwards → routes (started when v3 auto-started them, else printed as `pk forward`). Fixed rule ids make it idempotent. v3 never stored webhooks or tunnels; per-type notifications and port names/notes are reported as not carried over. Tested on all three
- [x] Share card renderer (1200×675 dark, 1080×1080 light) from a `CompareReport`: `portkiller_proto::card`, `pk compare … --card x.svg [--square]`, `pk card report.json`
- [x] Onboarding, command palette (macOS): onboarding lists the v4 features (Services, Automations, Routes) and offers the background daemon switch; ⌘K palette jumps to any page and shows / kills (with the usual confirmation) / opens / shares any running port, every word of the query matching
- [x] Notifications through `alert`: all three apps subscribe to `events` + `alerts`; a change refreshes at once, an automation's `notify` shows as a desktop notification (macOS UserNotifications, Windows tray balloon, Linux notify-send). Windows notifications were a stub that only wrote debug output; now real. Tested against real `pkd` on all three

## Release

- [x] Standalone `pk` + `pkd` binaries: `release-cli.yml` on `pk-v*` tags builds macOS (arm64, x86_64), Linux gnu (x86_64, arm64), Windows (x86_64, arm64) on native runners, plus completions and SHA256SUMS, into a prerelease. Not run on GitHub yet; packaging and the x86_64 macOS cross build checked locally
- [x] Ship `pkd` and `pk` inside each app bundle (`release.yml`)
  - [x] macOS: `build-app.sh` builds universal `pkd` + `pk` into `Contents/MacOS`; `release.yml` sets up Rust and signs both (hardened runtime) before the app, so notarization covers them. Built and verified locally; not run on GitHub yet
  - [x] Windows: `release.yml` builds `pk`/`pkd` for x64 and arm64, `dotnet publish -p:PkBinDir=…` copies them next to `PortKiller.exe`. Built on the VM
  - [x] Linux: `release.yml` builds them into the AppImage (`usr/share/port-killer/bin`) and checks they are there. Not run on GitHub yet
- [x] Homebrew formula pointing at the `pk-v*` archives: `packaging/homebrew/formula.sh` renders `Formula/pk.rb` from SHA256SUMS (macOS/Linux, arm/intel, `brew services` block); `release-cli.yml` pushes it to `productdevbook/homebrew-tap` with the existing deploy key. Installed, `brew test` and `brew audit` clean from a local tap; not run on GitHub yet
- [x] Sign / notarize the daemon with the macOS app: `release.yml` signs `Contents/MacOS/pkd` and `pk` with hardened runtime before the app, then notarizes the app and DMG, so both are covered. Wired with the existing Developer ID secrets; not run on GitHub yet (needs a push and a tag)
- [x] v4 README (install, commands, rule format checked against `pkd`, crate map)
- [x] Website: `website/` is one static page (no build): what PortKiller does, the share card drawn by `pk card` as the hero, CLI and config examples, install. Light/dark, checked at 1280 and 390 px. `.github/workflows/website.yml` publishes it to GitHub Pages on pushes to main that touch `website/`; Pages has to be switched to "GitHub Actions" in the repo settings once, and a custom domain is up to you
- [x] `CHANGELOG.md` for v4.0.0 (unreleased)
