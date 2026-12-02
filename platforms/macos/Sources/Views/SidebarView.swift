import SwiftUI

struct SidebarView: View {
    @Environment(AppState.self) private var appState

    @State private var showAddFavoritePopover = false
    @State private var showAddWatchPopover = false

    var body: some View {
        @Bindable var state = appState

        List(selection: $state.selectedSidebarItem) {
            Section("Categories") {
                sidebarRow(.allPorts, count: appState.ports.count)

                // Favorites row with add button
                favoritesRow

                // Watched row with add button
                watchedRow

                if appState.daemonAvailable {
                    sidebarRow(.services, count: appState.services.services.count)
                    sidebarRow(.automations, count: appState.rules.filter(\.enabled).count)
                    Label(SidebarItem.activity.title, systemImage: SidebarItem.activity.icon)
                        .tag(SidebarItem.activity)
                }
            }

            Section("Networking") {
                if appState.daemonAvailable {
                    sidebarRow(.routes, count: appState.routes.filter(\.isActive).count)
                }
                kubernetesPortForwardRow
                cloudflareTunnelsRow
            }

            Section("Process Types") {
                ForEach(ProcessType.allCases) { type in
                    sidebarRow(.processType(type), count: countForType(type))
                }
            }

            Section("Filters") {
                filterControls
            }

            Section {
                Label {
                    Text("Sponsors")
                } icon: {
                    Image(systemName: "heart.fill")
                        .foregroundStyle(Theme.Colors.sponsor)
                }
                .tag(SidebarItem.sponsors)

                Label("Settings", systemImage: "gear")
                    .tag(SidebarItem.settings)
            }
        }
        .listStyle(.sidebar)
    }

    // MARK: - Favorites Row

    private var favoritesRow: some View {
        Label {
            HStack {
                Text("Favorites")
                Spacer()

                Button {
                    showAddFavoritePopover = true
                } label: {
                    Image(systemName: "plus.circle.fill")
                        .foregroundStyle(.secondary)
                }
                .buttonStyle(.plain)
                .help("Add Favorite Port")
                .popover(isPresented: $showAddFavoritePopover) {
                    AddPortPopover(mode: .favorite) { port, _, _ in
                        appState.favorites.insert(port)
                    }
                }

                Text("\(favoritesCount)")
                    .foregroundStyle(Theme.Colors.muted)
                    .font(.system(size: 11, weight: .medium, design: .monospaced))
                    .frame(minWidth: 20)
            }
        } icon: {
            Image(systemName: "star.fill")
                .foregroundStyle(Theme.Colors.favorite)
        }
        .tag(SidebarItem.favorites)
        .contextMenu {
            Button {
                showAddFavoritePopover = true
            } label: {
                Label("Add Port...", systemImage: "plus")
            }
        }
    }

    // MARK: - Watched Row

    private var watchedRow: some View {
        Label {
            HStack {
                Text("Watched")
                Spacer()

                Button {
                    showAddWatchPopover = true
                } label: {
                    Image(systemName: "plus.circle.fill")
                        .foregroundStyle(.secondary)
                }
                .buttonStyle(.plain)
                .help("Add Watched Port")
                .popover(isPresented: $showAddWatchPopover) {
                    AddPortPopover(mode: .watch) { port, onStart, onStop in
                        appState.watchedPorts.append(
                            WatchedPort(port: port, notifyOnStart: onStart, notifyOnStop: onStop)
                        )
                    }
                }

                Text("\(watchedCount)")
                    .foregroundStyle(Theme.Colors.muted)
                    .font(.system(size: 11, weight: .medium, design: .monospaced))
                    .frame(minWidth: 20)
            }
        } icon: {
            Image(systemName: "eye.fill")
                .foregroundStyle(Theme.Colors.watched)
        }
        .tag(SidebarItem.watched)
        .contextMenu {
            Button {
                showAddWatchPopover = true
            } label: {
                Label("Add Port...", systemImage: "plus")
            }
        }
    }

    // MARK: - Kubernetes Port Forward Row

    private var kubernetesPortForwardRow: some View {
        Label {
            HStack {
                Text("K8s Port Forward")
                Spacer()

                // Status indicator
                StatusDot(color: appState.portForwardManager.allConnected && !appState.portForwardManager.connections.isEmpty ? Theme.Colors.statusSuccess : Theme.Colors.statusIdle)

                Text("\(appState.portForwardManager.connections.count)")
                    .foregroundStyle(Theme.Colors.muted)
                    .font(.system(size: 11, weight: .medium, design: .monospaced))
                    .frame(minWidth: 20)
            }
        } icon: {
            Image(systemName: "point.3.connected.trianglepath.dotted")
                .foregroundStyle(Theme.Colors.info)
        }
        .tag(SidebarItem.kubernetesPortForward)
    }

    // MARK: - Cloudflare Tunnels Row

    private var cloudflareTunnelsRow: some View {
        Label {
            HStack {
                Text("Cloudflare Tunnels")
                Spacer()

                let activeCount = appState.tunnelManager.activeTunnelCount + appState.namedTunnelManager.runningCount
                if activeCount > 0 {
                    StatusDot(color: Theme.Colors.statusSuccess)
                }

                let totalCount = appState.tunnelManager.tunnels.count + appState.namedTunnelManager.tunnels.count
                Text("\(totalCount)")
                    .foregroundStyle(Theme.Colors.muted)
                    .font(.system(size: 11, weight: .medium, design: .monospaced))
                    .frame(minWidth: 20)
            }
        } icon: {
            Image(systemName: "cloud.fill")
                .foregroundStyle(Theme.Colors.statusWarning)
        }
        .tag(SidebarItem.cloudflareTunnels)
    }

    // MARK: - Standard Row

    private func sidebarRow(_ item: SidebarItem, count: Int) -> some View {
        Label {
            HStack {
                Text(item.title)
                Spacer()
                Text("\(count)")
                    .foregroundStyle(Theme.Colors.muted)
                    .font(.system(size: 11, weight: .medium, design: .monospaced))
            }
        } icon: {
            Image(systemName: item.icon)
        }
        .tag(item)
    }

    // MARK: - Filter Controls

    @ViewBuilder
    private var filterControls: some View {
        @Bindable var state = appState

        VStack(alignment: .leading, spacing: Spacing.lg) {
            VStack(alignment: .leading, spacing: Spacing.xs) {
                Text("Port Range")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                HStack(spacing: Spacing.md) {
                    TextField("Min", value: $state.filter.minPort, format: .number.grouping(.never))
                        .textFieldStyle(.roundedBorder)
                        .frame(width: 60)
                    Text("-")
                        .foregroundStyle(.secondary)
                    TextField("Max", value: $state.filter.maxPort, format: .number.grouping(.never))
                        .textFieldStyle(.roundedBorder)
                        .frame(width: 60)
                }
            }

            if appState.filter.isActive {
                Button("Reset Filters") {
                    appState.filter.reset()
                }
                .font(.caption)
            }
        }
        .padding(.vertical, Spacing.xs)
    }

    // MARK: - Helpers

    private var favoritesCount: Int {
        appState.favorites.count
    }

    private var watchedCount: Int {
        appState.watchedPorts.count
    }

    private func countForType(_ type: ProcessType) -> Int {
        appState.ports.filter { $0.processType == type }.count
    }
}
