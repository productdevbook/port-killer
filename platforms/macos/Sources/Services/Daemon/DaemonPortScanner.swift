/**
 * DaemonPortScanner.swift
 * PortKiller
 *
 * Reads ports from pkd when it runs, so the app, `pk` and the activity log
 * see the same inventory and kills are recorded. Without the daemon every
 * call falls back to the in-app PortScanner.
 */

import Foundation

actor DaemonPortScanner: PortScannerProtocol {
    private let client: PKDClient
    private let local: PortScanner

    /// Whether the last call reached pkd (for the UI and diagnostics)
    private(set) var usingDaemon = false

    init(client: PKDClient = PKDClient(), local: PortScanner = PortScanner()) {
        self.client = client
        self.local = local
    }

    func scanPorts() async -> [PortInfo] {
        do {
            let rows: [PKDPortRow] = try client.call("ports.list", PKDListPorts())
            usingDaemon = true
            return rows
                .filter { $0.protocol == "tcp" && $0.pid != nil }
                .map(\.portInfo)
        } catch {
            usingDaemon = false
            return await local.scanPorts()
        }
    }

    func killProcess(pid: Int, force: Bool) async -> Bool {
        guard pid > 0 else { return false }
        if let outcome = kill(pid: pid, force: force) {
            return outcome.failed.isEmpty && !outcome.stopped.isEmpty
        }
        return await local.killProcess(pid: pid, force: force)
    }

    /// pkd escalates from graceful to force on its own
    func killProcessGracefully(pid: Int) async -> Bool {
        guard pid > 0 else { return false }
        if let outcome = kill(pid: pid, force: false) {
            return outcome.failed.isEmpty && !outcome.stopped.isEmpty
        }
        return await local.killProcessGracefully(pid: pid)
    }

    func findEstablishedPids(for port: Int) async -> Set<Int> {
        await local.findEstablishedPids(for: port)
    }

    /// nil when pkd could not be reached; an outcome (maybe with failures) otherwise
    private func kill(pid: Int, force: Bool) -> PKDKillOutcome? {
        do {
            let outcome: PKDKillOutcome = try client.call("kill", PKDKillParams.pid(pid, force: force))
            usingDaemon = true
            return outcome
        } catch PKDError.notRunning {
            usingDaemon = false
            return nil
        } catch PKDError.io {
            usingDaemon = false
            return nil
        } catch {
            // pkd answered with an error (e.g. no such process): don't retry locally
            return PKDKillOutcome(stopped: [], failed: [.init(pid: pid, error: String(describing: error))])
        }
    }
}
