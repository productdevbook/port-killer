import SwiftUI
import Defaults

struct MainWindowView: View {
    @Environment(AppState.self) private var appState
    @Environment(SponsorManager.self) private var sponsorManager
    @State private var columnVisibility = NavigationSplitViewVisibility.all
    @State private var showKillAllConfirmation = false
    @State private var showPalette = false
    @Default(.showInspector) private var showInspector
    @State private var window: NSWindow?
    /// The window's width before and after the inspector last widened it
    @State private var inspectorGrowth: (before: CGFloat, after: CGFloat)?

    /// The ports Kill All acts on: the visible list, running ones only
    private var killAllTargets: [PortInfo] {
        appState.filteredPorts.filter { $0.isActive && $0.pid > 0 }
    }

    var body: some View {
        @Bindable var state = appState

        NavigationSplitView(columnVisibility: $columnVisibility) {
            SidebarView()
                .navigationSplitViewColumnWidth(min: 180, ideal: 220, max: 280)
        } detail: {
            contentView
                .searchable(text: $state.filter.searchText, prompt: "Search ports, processes...")
                .navigationSplitViewColumnWidth(min: 300, ideal: 400, max: .infinity)
                .inspector(isPresented: inspectorBinding) {
                    detailView
                        .inspectorColumnWidth(min: 320, ideal: 400, max: 600)
                }
        }
        .navigationSplitViewStyle(.balanced)
        .background(WindowReader(window: $window))
        .onChange(of: inspectorBinding.wrappedValue) { _, shown in
            inspectorChanged(shown: shown)
        }
        .toolbar {
            toolbarContent
        }
        .sheet(isPresented: $showPalette) {
            CommandPalette()
        }
        .onAppear {
            // Ensure app is properly activated for keyboard input
            NSApp.setActivationPolicy(.regular)
            NSApp.activate(ignoringOtherApps: true)
        }
        .confirmationDialog(
            "Kill All Processes",
            isPresented: $showKillAllConfirmation
        ) {
            Button("Kill All (\(killAllTargets.count) processes)", role: .destructive) {
                Task {
                    await appState.killAll(killAllTargets)
                }
            }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Are you sure you want to kill all \(killAllTargets.count) processes? This action cannot be undone.")
        }
        .onKeyPress(.delete) {
            if let port = appState.selectedPort {
                Task {
                    await appState.killPort(port)
                }
                return .handled
            }
            return .ignored
        }
        .onKeyPress(.deleteForward) {
            if let port = appState.selectedPort {
                Task {
                    await appState.killPort(port)
                }
                return .handled
            }
            return .ignored
        }
    }

    /// Pages that have something to show in the inspector pane
    private var hasInspector: Bool {
        ![.settings, .sponsors, .routes, .services, .automations, .activity].contains(appState.selectedSidebarItem)
    }

    /// Persisted inspector visibility, forced hidden on pages without inspector content
    private var inspectorBinding: Binding<Bool> {
        Binding(
            get: { showInspector && hasInspector },
            set: { newValue in
                if hasInspector { showInspector = newValue }
            }
        )
    }

    /// The sidebar opens inside the window, but SwiftUI widens the window
    /// for the inspector when it doesn't fit, and widens it again when the
    /// inspector closes. Put the width back on close, unless the user has
    /// resized the window since
    private func inspectorChanged(shown: Bool) {
        guard let window else { return }
        if shown {
            let before = window.frame.width
            inspectorGrowth = nil
            // The widening is animated; read the width once it settled
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.8) {
                let after = window.frame.width
                if after > before + 1 { inspectorGrowth = (before, after) }
            }
        } else if let growth = inspectorGrowth {
            inspectorGrowth = nil
            guard abs(window.frame.width - growth.after) < 2 else { return }
            // After SwiftUI's own resize for the closing inspector
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) {
                var frame = window.frame
                frame.size.width = growth.before
                window.setFrame(frame, display: true, animate: true)
            }
        }
    }

    @ViewBuilder
    private var contentView: some View {
        switch appState.selectedSidebarItem {
        case .settings:
            SettingsView(state: appState, updateManager: appState.updateManager)
                .id("settings")
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .navigationSplitViewColumnWidth(min: 400, ideal: 600, max: .infinity)
        case .sponsors:
            SponsorsPageView(sponsorManager: sponsorManager)
                .id("sponsors")
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .navigationSplitViewColumnWidth(min: 400, ideal: 600, max: .infinity)
        case .kubernetesPortForward:
            PortForwarderSidebarContent()
                .id("port-forwarder")
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .navigationSplitViewColumnWidth(min: 400, ideal: 600, max: .infinity)
        case .cloudflareTunnels:
            CloudflareTunnelsView()
                .id("cloudflare-tunnels")
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .navigationSplitViewColumnWidth(min: 400, ideal: 600, max: .infinity)
        case .routes:
            RoutesView()
                .id("routes")
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .navigationSplitViewColumnWidth(min: 400, ideal: 600, max: .infinity)
        case .automations:
            AutomationsView()
                .id("automations")
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .navigationSplitViewColumnWidth(min: 400, ideal: 600, max: .infinity)
        case .services:
            ServicesView()
                .id("services")
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .navigationSplitViewColumnWidth(min: 400, ideal: 600, max: .infinity)
        case .activity:
            ActivityView()
                .id("activity")
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .navigationSplitViewColumnWidth(min: 400, ideal: 600, max: .infinity)
        default:
            VStack(spacing: 0) {
                PortTableView()
                    .background(Theme.Colors.surfaceCard)

                // Status bar
                statusBar
            }
        }
    }

    @ViewBuilder
    private var detailView: some View {
        if !hasInspector {
            EmptyView()
        } else if appState.selectedSidebarItem == .kubernetesPortForward {
            ConnectionLogPanel(connection: appState.selectedPortForwardConnection)
        } else if appState.selectedSidebarItem == .cloudflareTunnels {
            if let tunnel = appState.selectedNamedTunnel {
                NamedTunnelDetailView(tunnel: tunnel)
            } else {
                ContentUnavailableView {
                    Label("No Tunnel Selected", systemImage: "cloud")
                } description: {
                    Text("Select a tunnel from the list to view details")
                }
            }
        } else if let selectedPort = appState.selectedPort {
            PortDetailView(port: selectedPort)
        } else {
            ContentUnavailableView {
                Label("No Port Selected", systemImage: "network.slash")
            } description: {
                Text("Select a port from the list to view details")
            }
        }
    }

    private var statusBar: some View {
        HStack {
            // Port count
            Group {
                if appState.filter.isActive || appState.selectedSidebarItem != .allPorts {
                    Text("\(appState.filteredPorts.count) of \(appState.ports.count) ports")
                } else {
                    Text("\(appState.ports.count) ports listening")
                }
            }
            .font(.system(size: 12, design: .monospaced))
            .foregroundStyle(Theme.Colors.muted)

            Spacer()

            // Scanning indicator
            if appState.isRefreshingManually {
                ProgressView()
                    .controlSize(.small)
                Text("Scanning...")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        }
        .padding(.horizontal, Spacing.lg)
        .padding(.vertical, Spacing.md)
        .background(Theme.Colors.surfaceWindow)
    }

    @ToolbarContentBuilder
    private var toolbarContent: some ToolbarContent {
        ToolbarItemGroup(placement: .primaryAction) {
            Button {
                Task {
                    await appState.refreshManually()
                }
            } label: {
                Label("Refresh", systemImage: "arrow.clockwise")
            }
            .keyboardShortcut("r", modifiers: .command)
            .disabled(appState.isRefreshingManually)
            .help("Refresh port list (Cmd+R)")

            Button {
                showPalette = true
            } label: {
                Label("Commands", systemImage: "command")
            }
            .keyboardShortcut("k", modifiers: .command)
            .help("Command palette (Cmd+K)")

            Button {
                appState.selectedSidebarItem = .settings
            } label: {
                Label("Settings", systemImage: "gear")
            }
            .keyboardShortcut(",", modifiers: .command)
            .help("Open Settings (Cmd+,)")

            Button {
                showInspector.toggle()
            } label: {
                Label(showInspector ? "Hide Inspector" : "Show Inspector", systemImage: "sidebar.right")
            }
            .keyboardShortcut("i", modifiers: [.command, .option])
            .disabled(!hasInspector)
            .help("Toggle Inspector (Opt+Cmd+I)")
        }
    }
}

/// Hands the hosting NSWindow to SwiftUI
private struct WindowReader: NSViewRepresentable {
    @Binding var window: NSWindow?

    func makeNSView(context: Context) -> NSView {
        let view = NSView()
        DispatchQueue.main.async { window = view.window }
        return view
    }

    func updateNSView(_ nsView: NSView, context: Context) {
        if nsView.window !== window {
            DispatchQueue.main.async { window = nsView.window }
        }
    }
}
