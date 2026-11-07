import Foundation

struct PortFilter: Equatable, Sendable {
    var searchText: String = ""
    var minPort: Int? = nil
    var maxPort: Int? = nil
    var processTypes: Set<ProcessType> = Set(ProcessType.allCases)
    var showOnlyFavorites: Bool = false
    var showOnlyWatched: Bool = false

    var isActive: Bool {
        !searchText.isEmpty ||
        minPort != nil ||
        maxPort != nil ||
        processTypes.count < ProcessType.allCases.count ||
        showOnlyFavorites ||
        showOnlyWatched
    }

    func matches(_ port: PortInfo, favorites: Set<Int>, watched: [WatchedPort], customization: PortCustomization? = nil) -> Bool {
        // Search text filter
        if !searchText.isEmpty {
            let query = searchText.lowercased()
            let matches = port.processName.lowercased().contains(query) ||
                          String(port.port).contains(query) ||
                          String(port.pid).contains(query) ||
                          port.address.lowercased().contains(query) ||
                          port.user.lowercased().contains(query) ||
                          port.command.lowercased().contains(query) ||
                          (customization?.name?.lowercased().contains(query) ?? false) ||
                          (customization?.description?.lowercased().contains(query) ?? false)
            if !matches { return false }
        }

        // Port range filter
        if let min = minPort, port.port < min { return false }
        if let max = maxPort, port.port > max { return false }

        // Process type filter
        if !processTypes.contains(port.processType) { return false }

        // Favorites filter
        if showOnlyFavorites && !favorites.contains(port.port) { return false }

        // Watched filter
        if showOnlyWatched && !watched.contains(where: { $0.port == port.port }) { return false }

        return true
    }

    mutating func reset() {
        searchText = ""
        minPort = nil
        maxPort = nil
        processTypes = Set(ProcessType.allCases)
        showOnlyFavorites = false
        showOnlyWatched = false
    }
}

enum SidebarItem: Hashable, Identifiable, Sendable {
    case allPorts
    case favorites
    case watched
    case processType(ProcessType)
    case kubernetesPortForward
    case cloudflareTunnels
    case routes
    case services
    case automations
    case activity
    case sponsors
    case settings

    var id: String {
        switch self {
        case .allPorts: return "all"
        case .favorites: return "favorites"
        case .watched: return "watched"
        case .processType(let type): return "type-\(type.rawValue)"
        case .kubernetesPortForward: return "k8s-port-forward"
        case .cloudflareTunnels: return "cloudflare-tunnels"
        case .routes: return "routes"
        case .services: return "services"
        case .automations: return "automations"
        case .activity: return "activity"
        case .sponsors: return "sponsors"
        case .settings: return "settings"
        }
    }

    var title: String {
        switch self {
        case .allPorts: return "All Ports"
        case .favorites: return "Favorites"
        case .watched: return "Watched"
        case .processType(let type): return type.rawValue
        case .kubernetesPortForward: return "K8s Port Forward"
        case .cloudflareTunnels: return "Cloudflare Tunnels"
        case .routes: return "Routes"
        case .services: return "Services"
        case .automations: return "Automations"
        case .activity: return "Activity"
        case .sponsors: return "Sponsors"
        case .settings: return "Settings"
        }
    }

    /// Whether this selection shows the port list and port detail pane
    var showsPorts: Bool {
        switch self {
        case .allPorts, .favorites, .watched, .processType: return true
        case .kubernetesPortForward, .cloudflareTunnels, .routes, .services, .automations, .activity, .sponsors, .settings: return false
        }
    }

    var icon: String {
        switch self {
        case .allPorts: return "list.bullet"
        case .favorites: return "star.fill"
        case .watched: return "eye.fill"
        case .processType(let type): return type.icon
        case .kubernetesPortForward: return "point.3.connected.trianglepath.dotted"
        case .cloudflareTunnels: return "cloud.fill"
        case .routes: return "arrow.left.arrow.right"
        case .services: return "square.stack.3d.up"
        case .automations: return "bolt.fill"
        case .activity: return "clock.arrow.circlepath"
        case .sponsors: return "heart.fill"
        case .settings: return "gear"
        }
    }
}
