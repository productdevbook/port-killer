import Foundation

extension AppState {
    /// Refreshes on user request, showing the scanning indicator meanwhile.
    @discardableResult
    func refreshManually() async -> Bool {
        isRefreshingManually = true
        defer { isRefreshingManually = false }
        return await refresh()
    }

    /// Refreshes the port list by scanning for active ports.
    @discardableResult
    func refresh() async -> Bool {
        if isScanning {
            hasPendingRefreshRequest = true
            return false
        }

        var didChangeAny = false

        repeat {
            hasPendingRefreshRequest = false
            isScanning = true

            let scanned = await scanner.scanPorts()
            let previousPorts = ports
            let didChange = updatePorts(scanned)
            didChangeAny = didChangeAny || didChange

            // Check process type notifications for newly appeared ports
            if didChange {
                checkProcessTypeNotifications(oldPorts: previousPorts, newPorts: scanned)
            }

            // pkd runs these once the app's settings are synced to it
            if !automationsInDaemon {
                // Always update watcher state to keep transition baseline accurate.
                checkWatchedPorts()

                // Check auto-kill rules
                autoKillManager.check(ports: ports) { [weak self] port in
                    Task { await self?.killPort(port) }
                }
            }

            isScanning = false
        } while hasPendingRefreshRequest

        return didChangeAny
    }

    /// Updates the internal port list only if there are changes.
    /// Compares full values so per-port changes (e.g. a type override
    /// resolved at scan time) replace stale entries.
    @discardableResult
    func updatePorts(_ newPorts: [PortInfo]) -> Bool {
        guard Set(newPorts) != Set(ports) else { return false }

        ports = newPorts.sorted { a, b in
            let aFav = favorites.contains(a.port)
            let bFav = favorites.contains(b.port)
            if aFav != bFav { return aFav }
            return a.port < b.port
        }
        portsRevision += 1
        return true
    }

    /// Kills the process using the specified port: gracefully (SIGTERM, then
    /// SIGKILL after a grace period) or, with `force`, SIGKILL right away.
    /// pid 0 would signal the whole process group (kill(0, …)), so guard
    /// against inactive placeholders ever reaching the syscall.
    func killPort(_ port: PortInfo, force: Bool = false) async {
        guard port.isActive, port.pid > 0 else { return }
        let killed = force
            ? await scanner.killProcess(pid: port.pid, force: true)
            : await scanner.killProcessGracefully(pid: port.pid)
        if killed {
            ports.removeAll { $0.id == port.id }
            await refresh()
        }
    }

    /// Kills the listening process and all processes with ESTABLISHED connections to the port.
    func killPortDeep(_ port: PortInfo) async {
        guard port.isActive, port.pid > 0 else { return }

        // 1. Kill the listener
        _ = await scanner.killProcessGracefully(pid: port.pid)

        // 2. Find and kill ESTABLISHED connections
        let establishedPids = await scanner.findEstablishedPids(for: port.port)
        for pid in establishedPids where pid != port.pid {
            _ = await scanner.killProcessGracefully(pid: pid)
        }

        ports.removeAll { $0.id == port.id }
        await refresh()
    }

    /// Kills the given ports' processes: what the user sees (filters and
    /// search applied), never everything behind their back. Each process
    /// once, and never inactive placeholders.
    func killAll(_ targets: [PortInfo]) async {
        var seen = Set<Int>()
        for port in targets where port.isActive && port.pid > 0 && seen.insert(port.pid).inserted {
            _ = await scanner.killProcessGracefully(pid: port.pid)
        }
        await refresh()
    }
}
