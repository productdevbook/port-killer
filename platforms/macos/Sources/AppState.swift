import Foundation
import SwiftUI
import Defaults
import KeyboardShortcuts
import Sparkle

// MARK: - Defaults Keys

extension Defaults.Keys {
    static let favorites = Key<Set<Int>>("favorites", default: [])
    static let watchedPorts = Key<[WatchedPort]>("watchedPorts", default: [])
    static let useTreeView = Key<Bool>("useTreeView", default: false)
    static let hideSystemProcesses = Key<Bool>("hideSystemProcesses", default: false)
    static let skipKillConfirmation = Key<Bool>("skipKillConfirmation", default: false)
    static let refreshInterval = Key<Int>("refreshInterval", default: 5)
    /// Run the bundled pkd as a login item
    static let runDaemon = Key<Bool>("runDaemon", default: true)
    static let cloudflaredProtocol = Key<CloudflaredProtocol>("cloudflaredProtocol", default: .http2)

    // Main window: whether the right-hand inspector (detail) pane is visible
    static let showInspector = Key<Bool>("showInspector", default: true)

    // Process type overrides (processName → ProcessType.rawValue)
    static let processTypeOverrides = Key<[String: String]>("processTypeOverrides", default: [:])

    // Port labels (port number string → custom name)
    static let portLabels = Key<[String: String]>("portLabels", default: [:])

    // Port notes (port number string → freeform note)
    // Legacy: migrated into portCustomizations on launch
    static let portNotes = Key<[String: String]>("portNotes", default: [:])

    // Per-port customizations (port number string → name/description/folder/type)
    static let portCustomizations = Key<[String: PortCustomization]>("portCustomizations", default: [:])

    // One-time migration flag for portLabels/portNotes → portCustomizations
    static let hasMigratedCustomizations = Key<Bool>("hasMigratedCustomizations", default: false)

    // Process type notification filters (rawValues of enabled types, empty = disabled)
    static let notifyProcessTypes = Key<Set<String>>("notifyProcessTypes", default: [])

    // Auto-kill rules
    static let autoKillRules = Key<[AutoKillRule]>("autoKillRules", default: [])

    // Kubernetes-related keys
    static let customNamespaces = Key<[String]>("customNamespaces", default: [])

    // Onboarding
    static let hasCompletedOnboarding = Key<Bool>("hasCompletedOnboarding", default: false)

    // Sponsor-related keys
    static let sponsorCache = Key<SponsorCache?>("sponsorCache", default: nil)
    static let lastSponsorWindowShown = Key<Date?>("lastSponsorWindowShown", default: nil)
    static let sponsorDisplayInterval = Key<SponsorDisplayInterval>("sponsorDisplayInterval", default: .bimonthly)
}

// MARK: - Keyboard Shortcuts

extension KeyboardShortcuts.Name {
    static let toggleMainWindow = Self("toggleMainWindow")
}

// MARK: - App State

/// AppState manages the core application state including ports, favorites,
/// watched ports, filters, keyboard shortcuts, and auto-refresh functionality.
@Observable
@MainActor
final class AppState {
    // MARK: - Decomposed State Objects

    /// Manages favorite ports (extracted state)
    let favoritesState: FavoritesState

    /// Manages watched ports (extracted state)
    let watchedPortsState: WatchedPortsState

    /// Manages per-port customizations (extracted state)
    let customizationsState: CustomizationsState

    // MARK: - Port State

    /// All currently scanned ports
    var ports: [PortInfo] = []

    /// Bumped whenever `updatePorts` replaces `ports` with changed values.
    /// Cache keys use it so any per-port change (not just the first row)
    /// invalidates cached filtered results.
    var portsRevision = 0

    /// Whether a port scan is currently in progress (re-entrancy guard).
    /// Not observed: background scans run every few seconds, and flipping an
    /// observed flag twice per scan rebuilt the toolbar and status bar on
    /// every tick, steadily growing SwiftUI's memory in long-running sessions.
    @ObservationIgnored var isScanning = false

    /// Whether a user-initiated refresh is in progress (drives UI indicators)
    var isRefreshingManually = false

    // MARK: - Filter State

    /// Current filter settings for the port list
    var filter = PortFilter()

    /// Currently selected sidebar item (affects which ports are shown)
    var selectedSidebarItem: SidebarItem = .allPorts

    /// pkd's activity log, newest first
    var activity: [PKDEvent] = []
    /// Whether pkd answered the last activity load (shows the pages that
    /// only pkd can fill: Services, Activity)
    var daemonAvailable = false
    /// pkd's services, grouped by project
    var services = PKDInventory.empty
    /// pkd's routes: tunnels out and forwards in, live and recent
    var routes: [PKDRoute] = []
    /// pkd's automations, in config.toml order
    var rules: [PKDRule] = []

    /// ID of the currently selected port in the detail view
    var selectedPortID: String? = nil

    /// The currently selected port, if any.
    /// Falls back to filteredPorts so inactive favorite/watched placeholders
    /// (which are synthesized during filtering, never stored in `ports`)
    /// can be selected and customized.
    var selectedPort: PortInfo? {
        guard let id = selectedPortID else { return nil }
        return ports.first { $0.id == id } ?? filteredPorts.first { $0.id == id }
    }

    /// ID of the currently selected port-forward connection
    var selectedPortForwardConnectionId: UUID? = nil

    /// Tunnel UUID of the currently selected named tunnel (for the right-pane detail view).
    var selectedNamedTunnelID: String? = nil

    /// The currently selected named tunnel, if any.
    var selectedNamedTunnel: NamedCloudflareTunnel? {
        guard let id = selectedNamedTunnelID else { return nil }
        return namedTunnelManager.tunnels.first { $0.tunnelID == id }
    }

    /// The currently selected port-forward connection, if any
    var selectedPortForwardConnection: PortForwardConnectionState? {
        guard let id = selectedPortForwardConnectionId else { return nil }
        return portForwardManager.connections.first { $0.id == id }
    }

    // MARK: - Cached Filtered Ports (Memory Optimization)

    /// Cache for filtered ports to avoid repeated allocations
    @ObservationIgnored private var _cachedFilteredPorts: [PortInfo] = []
    @ObservationIgnored private var _filterCacheKey: FilterCacheKey?

    /// Cache key to detect when recalculation is needed
    private struct FilterCacheKey: Equatable {
        let portsCount: Int
        let portsRevision: Int
        let sidebarItem: SidebarItem
        let filterActive: Bool
        let filterText: String
        let hideSystem: Bool
        let favoritesCount: Int
        let watchedCount: Int
        let customizationsHash: Int
    }

    /// Returns filtered ports based on sidebar selection and active filters.
    /// Uses caching to avoid repeated array allocations on each access.
    var filteredPorts: [PortInfo] {
        let currentKey = FilterCacheKey(
            portsCount: ports.count,
            portsRevision: portsRevision,
            sidebarItem: selectedSidebarItem,
            filterActive: filter.isActive,
            filterText: filter.searchText,
            hideSystem: Defaults[.hideSystemProcesses],
            favoritesCount: favorites.count,
            watchedCount: watchedPorts.count,
            customizationsHash: customizationsState.customizations.hashValue
        )

        // Return cached value if nothing changed
        if currentKey == _filterCacheKey {
            return _cachedFilteredPorts
        }

        // Recompute and cache
        _cachedFilteredPorts = computeFilteredPorts()
        _filterCacheKey = currentKey
        return _cachedFilteredPorts
    }

    /// Computes filtered ports (called only when cache is invalidated)
    private func computeFilteredPorts() -> [PortInfo] {
        if case .settings = selectedSidebarItem { return [] }

        var result: [PortInfo]

        switch selectedSidebarItem {
        case .allPorts, .settings, .sponsors, .kubernetesPortForward, .cloudflareTunnels, .routes, .services, .automations, .activity:
            result = ports
        case .favorites:
            var activePorts = Set<Int>()
            result = ports.compactMap { port -> PortInfo? in
                guard favorites.contains(port.port) else { return nil }
                activePorts.insert(port.port)
                return port
            }
            for favPort in favorites where !activePorts.contains(favPort) {
                result.append(PortInfo.inactive(port: favPort))
            }
        case .watched:
            let watchedPortNumbers = Set(watchedPorts.map { $0.port })
            var activePorts = Set<Int>()
            result = ports.compactMap { port -> PortInfo? in
                guard watchedPortNumbers.contains(port.port) else { return nil }
                activePorts.insert(port.port)
                return port
            }
            for watchedPort in watchedPortNumbers where !activePorts.contains(watchedPort) {
                result.append(PortInfo.inactive(port: watchedPort))
            }
        case .processType(let type):
            result = ports.filter { $0.processType == type }
        }

        if filter.isActive {
            result = result.filter {
                filter.matches($0, favorites: favorites, watched: watchedPorts, customization: customizationsState.customization(for: $0.port))
            }
        }

        if Defaults[.hideSystemProcesses] {
            result = result.filter { $0.processType != .system }
        }

        return result
    }

    // MARK: - Backward Compatibility Accessors

    /// Port numbers marked as favorites by the user (delegates to FavoritesState)
    var favorites: Set<Int> {
        get { favoritesState.favorites }
        set { favoritesState.favorites = newValue }
    }

    /// Ports being watched for state changes (delegates to WatchedPortsState)
    var watchedPorts: [WatchedPort] {
        get { watchedPortsState.watchedPorts }
        set { watchedPortsState.watchedPorts = newValue }
    }

    /// Tracks previous port states for watch notifications (delegates to WatchedPortsState)
    var previousPortStates: [Int: Bool] {
        get { watchedPortsState.previousPortStates }
        set { watchedPortsState.previousPortStates = newValue }
    }

    // MARK: - Managers

    /// Manages Sparkle auto-update functionality
    let updateManager = UpdateManager()

    /// Manages Kubernetes port-forward connections
    let portForwardManager = PortForwardManager()

    /// Manages Cloudflare Quick Tunnel connections (ephemeral `*.trycloudflare.com`)
    let tunnelManager: TunnelManager

    /// Manages persistent (named) Cloudflare tunnels discovered from `~/.cloudflared/`
    let namedTunnelManager: NamedTunnelManager

    /// Evaluates auto-kill rules against the scanned ports
    let autoKillManager = AutoKillManager()

    // MARK: - Internal Properties (for extensions)

    /// Port scanning actor
    let scanner: PortScannerProtocol

    /// Background task for auto-refresh
    @ObservationIgnored var refreshTask: Task<Void, Never>?
    /// Coalesces concurrent refresh requests into a single follow-up scan.
    @ObservationIgnored var hasPendingRefreshRequest = false
    /// pkd's activity feed: a port opening, closing or being killed refreshes
    /// at once, automation alerts show as notifications, and pkd's tunnels
    /// follow their routes
    @ObservationIgnored var daemonEvents: PKDSubscription?
    /// Hands favorites, watched ports and auto-kill rules to pkd
    @ObservationIgnored let daemonSync = DaemonSync()

    /// pkd runs the watched-port and auto-kill automations, so the app
    /// doesn't run its own copies (which would notify and kill twice)
    var automationsInDaemon: Bool {
        daemonSync.owned && daemonEvents?.isConnected == true
    }

    // MARK: - Initialization

    init(
        scanner: PortScannerProtocol = DaemonPortScanner(),
        favoritesState: FavoritesState? = nil,
        watchedPortsState: WatchedPortsState? = nil,
        customizationsState: CustomizationsState? = nil
    ) {
        self.scanner = scanner
        self.favoritesState = favoritesState ?? FavoritesState()
        self.watchedPortsState = watchedPortsState ?? WatchedPortsState()
        self.customizationsState = customizationsState ?? CustomizationsState()

        let cloudflared = CloudflaredService()
        self.tunnelManager = TunnelManager(cloudflaredService: cloudflared)
        self.namedTunnelManager = NamedTunnelManager(cloudflaredService: cloudflared)

        setupKeyboardShortcuts()
        startAutoRefresh()
        if scanner is DaemonPortScanner {
            daemonEvents = PKDSubscription(topics: ["events", "alerts", "routes"]) { [weak self] method, params in
                if method == "alert" {
                    // pkd's automations notify through the app
                    guard let params, let alert = try? JSONDecoder().decode(PKDAlert.self, from: params) else { return }
                    Task { @MainActor in NotificationService.shared.notify(title: alert.title, body: alert.body) }
                } else if method == "route" {
                    guard let params, let route = try? PKDClient.decoder.decode(PKDRoute.self, from: params) else { return }
                    Task { @MainActor in
                        self?.tunnelManager.apply(route)
                        await self?.refreshRoutes()
                    }
                } else if method == "subscribed" {
                    // (Re)connected: hand the app's automations over, then catch up
                    Task { @MainActor in
                        self?.daemonSync.schedule()
                        await self?.refresh()
                        await self?.refreshActivity()
                        await self?.refreshServices()
                        await self?.refreshRoutes()
                        await self?.refreshRules()
                        await self?.tunnelManager.syncRoutes()
                    }
                } else {
                    Task { @MainActor in
                        await self?.refresh()
                        await self?.refreshActivity()
                        await self?.refreshServices()
                    }
                }
            }
            daemonSync.start()
        }
    }

    deinit {
        refreshTask?.cancel()
        daemonEvents?.stop()
    }
}
