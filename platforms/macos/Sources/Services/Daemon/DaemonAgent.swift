/**
 * DaemonAgent.swift
 * PortKiller
 *
 * The app ships pkd in Contents/MacOS and a launch agent for it in
 * Contents/Library/LaunchAgents. On launch it registers that agent with
 * SMAppService, so pkd starts now and at every login, unless a daemon
 * already answers (e.g. `pk daemon install` or `brew services`).
 */

import Foundation
import ServiceManagement
import Defaults
import os

nonisolated enum DaemonAgent {
    static let plistName = "com.portkiller.app.pkd.plist"
    private static let logger = Logger(subsystem: "com.portkiller.app", category: "Daemon")

    /// Whether this build carries pkd (a `swift run` build does not)
    static var isBundled: Bool {
        let plist = Bundle.main.bundleURL
            .appending(path: "Contents/Library/LaunchAgents/\(plistName)")
        return FileManager.default.fileExists(atPath: plist.path)
    }

    static var service: SMAppService {
        SMAppService.agent(plistName: plistName)
    }

    /// Follow the "Background daemon" setting (at launch and when it changes)
    static func apply(_ run: Bool) {
        guard isBundled else { return }
        if run {
            ensureRunning()
        } else {
            Task.detached(priority: .utility) {
                guard service.status != .notRegistered else { return }
                // Unregistering also stops the running pkd
                do {
                    try await service.unregister()
                    logger.info("pkd login item removed")
                } catch {
                    logger.error("could not remove pkd: \(error.localizedDescription, privacy: .public)")
                }
            }
        }
    }

    /// Start pkd through the bundled agent when nothing else runs one
    private static func ensureRunning() {
        Task.detached(priority: .utility) {
            if PKDClient().isRunning() {
                return
            }
            let agent = service
            switch agent.status {
            case .enabled:
                // Maybe still starting (right after login); if it stays
                // silent the registration is stale, e.g. the app moved
                try? await Task.sleep(for: .seconds(3))
                if PKDClient().isRunning() { return }
                try? await agent.unregister()
                register(agent)
            case .requiresApproval:
                logger.notice("pkd login item waits for approval in System Settings")
            default:
                register(agent)
            }
        }
    }

    private static func register(_ agent: SMAppService) {
        do {
            try agent.register()
            logger.info("pkd registered as a login item")
        } catch {
            logger.error("could not register pkd: \(error.localizedDescription, privacy: .public)")
        }
    }
}
