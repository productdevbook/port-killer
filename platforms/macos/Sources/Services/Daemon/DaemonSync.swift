/**
 * DaemonSync.swift
 * PortKiller
 *
 * Hands the app's favorites, watched ports and auto-kill rules to pkd as
 * rules, and keeps them in step: on connect and after every edit the app
 * runs its bundled `pk migrate --sync`, which matches config.toml to the
 * app's settings (fixed `v3-…` rule ids, so nothing doubles). Once that
 * succeeds pkd runs the automations, even with the app closed, and the
 * app stops running its own copies.
 */

import Foundation
import Defaults
import os

@MainActor
final class DaemonSync {
    private nonisolated static let logger = Logger(subsystem: "com.portkiller.app", category: "DaemonSync")

    /// pkd holds the app's automations as of the last sync
    private(set) var owned = false

    private var watch: Task<Void, Never>?
    private var pending: Task<Void, Never>?

    /// The bundled CLI (absent in a `swift run` build)
    nonisolated static var pk: URL? {
        let url = Bundle.main.bundleURL.appending(path: "Contents/MacOS/pk")
        return FileManager.default.isExecutableFile(atPath: url.path) ? url : nil
    }

    /// Follow edits to the synced settings
    func start() {
        guard Self.pk != nil, watch == nil else { return }
        watch = Task { [weak self] in
            for await _ in Defaults.updates(
                [.favorites, .watchedPorts, .autoKillRules, .refreshInterval, .hideSystemProcesses],
                initial: false
            ) {
                self?.schedule()
            }
        }
    }

    /// Sync soon; a burst of edits makes one run
    func schedule() {
        guard let pk = Self.pk else { return }
        pending?.cancel()
        pending = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(800))
            guard !Task.isCancelled else { return }
            let ok = await Self.run(pk)
            self?.owned = ok
        }
    }

    func stop() {
        watch?.cancel()
        pending?.cancel()
    }

    private nonisolated static func run(_ pk: URL) async -> Bool {
        await Task.detached(priority: .utility) {
            let process = Process()
            process.executableURL = pk
            process.arguments = ["migrate", "--sync", "--json"]
            process.standardOutput = FileHandle.nullDevice
            let errors = Pipe()
            process.standardError = errors
            do {
                try process.run()
            } catch {
                logger.error("pk migrate --sync: \(error.localizedDescription, privacy: .public)")
                return false
            }
            let message = errors.fileHandleForReading.readDataToEndOfFile()
            process.waitUntilExit()
            if process.terminationStatus != 0 {
                logger.error("pk migrate --sync failed: \(String(decoding: message, as: UTF8.self), privacy: .public)")
                return false
            }
            return true
        }.value
    }
}
