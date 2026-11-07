import Foundation
import AppKit

// MARK: - Tunnel Manager

/// Manages Cloudflare Quick Tunnel connections
/// Coordinates between TunnelState (UI) and CloudflaredService (process management)
@Observable
@MainActor
final class TunnelManager {
    /// Observable state for UI (extracted)
    let state: TunnelState

    /// The cloudflared service actor (shared with NamedTunnelManager).
    let cloudflaredService: CloudflaredService

    /// Task for cleaning up orphaned tunnels from previous sessions
    @ObservationIgnored private var cleanupTask: Task<Void, Never>?

    /// pkd, which runs tunnels that outlive the app; nil to always run
    /// cloudflared in-process
    @ObservationIgnored let daemon: PKDClient?

    /// Routes this app asked for, so only those copy their URL when live
    @ObservationIgnored private var requested: Set<String> = []

    // MARK: - Backward Compatibility Accessors

    /// Active tunnel states (delegates to state)
    var tunnels: [CloudflareTunnelState] {
        get { state.tunnels }
        set { state.tunnels = newValue }
    }

    /// Number of currently active tunnels
    var activeTunnelCount: Int {
        state.activeTunnelCount
    }

    /// Cached installation status
    var isCloudflaredInstalled: Bool {
        state.isCloudflaredInstalled
    }

    // MARK: - Initialization

    init(
        state: TunnelState = TunnelState(),
        cloudflaredService: CloudflaredService = CloudflaredService(),
        daemon: PKDClient? = PKDClient()
    ) {
        self.state = state
        self.cloudflaredService = cloudflaredService
        self.daemon = daemon

        // Check initial installation status
        state.setInstalled(cloudflaredService.isInstalled)

        // Clean up any orphaned tunnel processes from previous crashed sessions
        cleanupTask = Task {
            await cleanupOrphanedTunnels()
        }
    }

    /// Re-check cloudflared installation status (call after user installs)
    func recheckInstallation() {
        state.setInstalled(cloudflaredService.isInstalled)
    }

    /// Kill any stray cloudflared tunnel processes from previous sessions
    private func cleanupOrphanedTunnels() async {
        // Only the app's own command line (`cloudflared tunnel --url …`):
        // pkd's tunnels (`tunnel --no-autoupdate --url …`) outlive the app
        // on purpose and must survive its restart
        await ProcessExecutor.runDiscardingOutput(
            "/usr/bin/pkill",
            arguments: ["-9", "-f", "cloudflared tunnel --url "]
        )
    }

    // MARK: - Tunnel Operations

    /// Start a tunnel for the specified port
    func startTunnel(for port: Int, portInfoId: String? = nil) {
        Task {
            await cleanupTask?.value
            await _startTunnelImpl(for: port, portInfoId: portInfoId)
        }
    }

    /// Internal implementation of startTunnel after cleanup is complete
    private func _startTunnelImpl(for port: Int, portInfoId: String? = nil) async {
        // Check if tunnel already exists for this port
        if let existing = state.tunnel(for: port) {
            if existing.status != .error {
                if let url = existing.tunnelURL {
                    ClipboardService.copy(url)
                }
                return
            }
            // Prevent accumulating stale error entries for repeated retries. The error
            // status can come from a log line while cloudflared is still running, so stop
            // the old process and drop its tracked Process/Pipe/handlers, not just the UI row.
            await cloudflaredService.stopTunnel(id: existing.id)
            state.removeTunnel(id: existing.id)
        }

        if await startThroughDaemon(port: port, portInfoId: portInfoId) {
            return
        }

        let tunnelState = CloudflareTunnelState(port: port, portInfoId: portInfoId)
        state.addTunnel(tunnelState)
        tunnelState.status = .starting

        Task { [weak self, weak tunnelState] in
            guard let self = self, let tunnelState = tunnelState else { return }

            // Set URL handler with proper weak capture in inner Task
            let urlHandler: @Sendable (String) -> Void = { [weak tunnelState] url in
                guard tunnelState != nil else { return }
                Task { @MainActor [weak tunnelState] in
                    guard let tunnelState = tunnelState else { return }
                    tunnelState.tunnelURL = url
                    tunnelState.status = .active
                    tunnelState.startTime = Date()
                    ClipboardService.copy(url)
                    NotificationService.shared.notify(
                        title: "Tunnel Active",
                        body: "Port \(tunnelState.port) available at \(url.shortenedTunnelURL)"
                    )
                }
            }
            await self.cloudflaredService.setURLHandler(for: tunnelState.id, handler: urlHandler)

            // Set error handler with proper weak capture in inner Task
            let errorHandler: @Sendable (String) -> Void = { [weak tunnelState] error in
                guard let tunnelState = tunnelState else { return }
                Task { @MainActor [weak tunnelState] in
                    guard let tunnelState = tunnelState else { return }
                    tunnelState.lastError = error
                    if tunnelState.status != .active {
                        tunnelState.status = .error
                    }
                }
            }
            await self.cloudflaredService.setErrorHandler(for: tunnelState.id, handler: errorHandler)

            // Set log handler to capture all output lines
            let logHandler: @Sendable (String) -> Void = { [weak tunnelState] line in
                guard let tunnelState = tunnelState else { return }
                let entry = TunnelLogEntry.parse(line)
                Task { @MainActor [weak tunnelState] in
                    tunnelState?.addLogEntry(entry)
                }
            }
            await self.cloudflaredService.setLogHandler(for: tunnelState.id, handler: logHandler)

            do {
                let process = try await self.cloudflaredService.startTunnel(id: tunnelState.id, port: port)
                try? await Task.sleep(for: .seconds(3))

                if !process.isRunning && tunnelState.status != .active {
                    // Release the exited Process, its Pipe, output task and handlers
                    await self.cloudflaredService.stopTunnel(id: tunnelState.id)
                    await MainActor.run {
                        tunnelState.status = .error
                        tunnelState.lastError = "Process terminated unexpectedly"
                    }
                }
            } catch {
                // Clean up handlers on error
                await self.cloudflaredService.removeHandlers(for: tunnelState.id)
                await MainActor.run {
                    tunnelState.status = .error
                    tunnelState.lastError = error.localizedDescription
                }
            }
        }
    }

    /// Stop the tunnel for the specified port
    func stopTunnel(for port: Int) {
        guard let tunnel = state.tunnel(for: port) else { return }
        stopTunnel(id: tunnel.id)
    }

    /// Stop a tunnel by its ID
    func stopTunnel(id: UUID) {
        guard let tunnel = tunnels.first(where: { $0.id == id }) else { return }
        tunnel.status = .stopping

        Task {
            if let route = tunnel.routeID {
                await stopRoute(route)
            } else {
                await cloudflaredService.stopTunnel(id: id)
            }
            state.removeTunnel(id: id)
        }
    }

    /// Stop all active tunnels, pkd's included
    func stopAllTunnels() async {
        for tunnel in tunnels {
            tunnel.status = .stopping
        }
        for route in tunnels.compactMap(\.routeID) {
            await stopRoute(route)
        }
        await cloudflaredService.stopAllTunnels()
        state.removeAllTunnels()
    }

    /// Stop the tunnels the app runs itself (on quit); pkd's keep running
    func stopLocalTunnels() async {
        await cloudflaredService.stopAllTunnels()
        state.tunnels.removeAll { $0.routeID == nil }
    }

    /// Get the tunnel state for a port
    func tunnelState(for port: Int) -> CloudflareTunnelState? {
        state.tunnel(for: port)
    }

    /// Check if a port has an active tunnel
    func hasTunnel(for port: Int) -> Bool {
        state.hasTunnel(for: port)
    }

    /// Copy the tunnel URL for a port to clipboard
    func copyURL(for port: Int) {
        guard let tunnel = state.tunnel(for: port),
              let url = tunnel.tunnelURL else { return }
        ClipboardService.copy(url)
    }

    /// Open the tunnel URL in browser
    func openURL(for port: Int) {
        guard let tunnel = state.tunnel(for: port),
              let urlString = tunnel.tunnelURL,
              let url = URL(string: urlString) else { return }
        NSWorkspace.shared.open(url)
    }

    // MARK: - pkd

    /// Ask pkd for the tunnel. False when pkd isn't running, so the app
    /// runs cloudflared itself.
    private func startThroughDaemon(port: Int, portInfoId: String?) async -> Bool {
        guard let daemon else { return false }
        let result = await Task.detached(priority: .userInitiated) { () -> Result<PKDRoute, PKDError> in
            do {
                return .success(try daemon.call("routes.start", PKDRouteStart.quickTunnel(port: port)))
            } catch let error as PKDError {
                return .failure(error)
            } catch {
                return .failure(.io(error.localizedDescription))
            }
        }.value

        let tunnelState = CloudflareTunnelState(port: port, portInfoId: portInfoId)
        switch result {
        case .failure(.notRunning):
            return false
        case .failure(let error):
            tunnelState.status = .error
            tunnelState.lastError = error.message
            state.addTunnel(tunnelState)
        case .success(let route):
            requested.insert(route.id)
            tunnelState.routeID = route.id
            state.addTunnel(tunnelState)
            apply(route)
        }
        return true
    }

    private func stopRoute(_ id: String) async {
        guard let daemon else { return }
        requested.remove(id)
        _ = await Task.detached(priority: .userInitiated) {
            try? daemon.call("routes.stop", PKDRouteID(id: id), as: AnyRouteReply.self)
        }.value
    }

    /// pkd's route changed state (a `route` notification)
    func apply(_ route: PKDRoute) {
        guard route.spec.via == "cloudflare_quick" else { return }
        let tunnel = tunnels.first { $0.routeID == route.id } ?? {
            // Started elsewhere (`pk expose`, another shell): show it too
            guard route.isActive else { return nil }
            let tunnel = CloudflareTunnelState(port: route.spec.localPort)
            tunnel.routeID = route.id
            state.addTunnel(tunnel)
            return tunnel
        }()
        guard let tunnel else { return }

        switch route.state {
        case "live":
            let wasActive = tunnel.status == .active
            tunnel.status = .active
            tunnel.tunnelURL = route.address
            tunnel.lastError = nil
            if tunnel.startTime == nil { tunnel.startTime = Date() }
            if !wasActive, requested.contains(route.id), let url = route.address {
                ClipboardService.copy(url)
                NotificationService.shared.notify(
                    title: "Tunnel Active",
                    body: "Port \(tunnel.port) available at \(url.shortenedTunnelURL)"
                )
            }
        case "starting", "reconnecting":
            tunnel.status = .starting
        case "failed":
            // pkd forgets it; keep the row so the error shows
            tunnel.status = .error
            tunnel.lastError = route.error
            tunnel.routeID = nil
            requested.remove(route.id)
        default:
            requested.remove(route.id)
            state.removeTunnel(id: tunnel.id)
        }
    }

    /// Match the list to pkd's routes, after (re)connecting
    func syncRoutes() async {
        guard let daemon else { return }
        guard let routes = await Task.detached(priority: .utility, operation: { () -> [PKDRoute]? in
            try? daemon.call("routes.list", [String: String]())
        }).value else { return }
        let ids = Set(routes.map(\.id))
        state.tunnels.removeAll { $0.routeID.map { !ids.contains($0) } ?? false }
        routes.forEach(apply)
    }

    // MARK: - Helpers

    private func shortenedURL(_ url: String) -> String {
        url.replacingOccurrences(of: "https://", with: "")
    }
}

/// `routes.stop` answers with the stopped route; nothing here needs it
private nonisolated struct AnyRouteReply: Decodable, Sendable {}
