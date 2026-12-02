/**
 * RoutesView.swift
 * PortKiller
 *
 * Every route pkd runs: tunnels out (Cloudflare, Tailscale, ngrok) and
 * forwards in (kubectl), with where each can be reached. Expose starts a
 * new outbound one; it keeps running after the app quits.
 */

import SwiftUI

struct RoutesView: View {
    @Environment(AppState.self) private var appState

    @State private var showExpose = false
    @State private var failure: String?
    @State private var stopping: Set<String> = []

    private var outbound: [PKDRoute] { appState.routes.filter { !$0.isInbound } }
    private var inbound: [PKDRoute] { appState.routes.filter(\.isInbound) }

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.xl) {
            PageHeader(title: "Routes") {
                Text("\(appState.routes.filter(\.isActive).count) running")
                    .font(.system(size: 12))
                    .foregroundStyle(Theme.Colors.muted)
                Button {
                    Task { await appState.refreshRoutes() }
                } label: {
                    Image(systemName: "arrow.clockwise")
                }
                .buttonStyle(.pk(.secondary, height: 32))
                .help("Reload")
                Button("Expose port") { showExpose = true }
                    .buttonStyle(.pk(.strong, height: 32))
            }

            if let failure {
                AlertBanner(icon: "exclamationmark.triangle.fill", title: "Route failed", message: failure, tint: Theme.Colors.statusError) {
                    Button("Dismiss") { self.failure = nil }
                        .buttonStyle(.pk(.secondary))
                }
                .clipShape(RoundedRectangle(cornerRadius: Radius.card))
            }

            if appState.routes.isEmpty {
                ContentUnavailableView {
                    Label("No Routes", systemImage: SidebarItem.routes.icon)
                } description: {
                    Text("Share a local port through Cloudflare, Tailscale or ngrok, or bring a Kubernetes service to localhost with `pk forward`")
                } actions: {
                    Button("Expose port") { showExpose = true }
                        .buttonStyle(.pk(.primary, height: 36))
                }
                .frame(maxHeight: .infinity)
            } else {
                ScrollView {
                    VStack(spacing: Spacing.xl) {
                        group("Outbound", sub: "Local ports shared out", routes: outbound)
                        group("Inbound", sub: "Cluster services forwarded to localhost", routes: inbound)
                    }
                }
            }
        }
        .padding(.horizontal, 22)
        .padding(.vertical, 18)
        .background(Theme.Colors.surfaceWindow)
        .sheet(isPresented: $showExpose) {
            ExposeSheet { start in
                failure = await appState.startRoute(start)
            }
        }
        .task { await appState.refreshRoutes() }
    }

    @ViewBuilder
    private func group(_ title: String, sub: String, routes: [PKDRoute]) -> some View {
        if !routes.isEmpty {
            PageCard {
                VStack(spacing: 0) {
                    HStack(alignment: .firstTextBaseline, spacing: 10) {
                        Text(title).font(.system(size: 14, weight: .bold))
                        Text(sub).font(.system(size: 12)).foregroundStyle(Theme.Colors.muted)
                        Spacer()
                    }
                    .padding(.horizontal, Spacing.xl)
                    .padding(.vertical, Spacing.lg)
                    ForEach(routes) { route in
                        Divider().overlay(Theme.Colors.divider)
                        RouteRow(route: route, stopping: stopping.contains(route.id)) {
                            stopping.insert(route.id)
                            Task {
                                failure = await appState.stopRoute(route.id)
                                stopping.remove(route.id)
                            }
                        }
                    }
                }
            }
        }
    }
}

struct RouteRow: View {
    let route: PKDRoute
    let stopping: Bool
    let onStop: () -> Void

    private var target: String {
        route.address?.replacingOccurrences(of: "https://", with: "").replacingOccurrences(of: "http://", with: "")
            ?? route.spec.resource ?? "—"
    }

    var body: some View {
        HStack(spacing: 14) {
            StatusDot(color: Self.color(route.state))
                .accessibilityHidden(true)

            HStack(spacing: 8) {
                if route.isInbound {
                    RouteChip(label: route.spec.resource ?? "cluster", kind: .cluster)
                    arrow
                    RouteChip(label: "kubectl", kind: .cluster)
                    arrow
                    RouteChip(label: "localhost:\(route.spec.localPort)")
                } else {
                    RouteChip(label: "localhost:\(route.spec.localPort)")
                    arrow
                    RouteChip(label: route.provider, kind: route.chipKind)
                    arrow
                    RouteChip(label: target, kind: route.chipKind)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)

            VStack(alignment: .trailing, spacing: 1) {
                Text(route.state.capitalized)
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundStyle(Self.color(route.state))
                if let detail = route.error ?? route.reason {
                    Text(detail)
                        .font(.system(size: 11))
                        .foregroundStyle(Theme.Colors.muted)
                        .lineLimit(1)
                }
            }
            .frame(width: 130, alignment: .trailing)

            if let address = route.address, route.isActive {
                Button {
                    ClipboardService.copy(address)
                } label: {
                    Image(systemName: "doc.on.doc")
                }
                .buttonStyle(.pk(.secondary))
                .help("Copy address")
            }

            if route.isActive {
                if stopping {
                    ProgressView().controlSize(.small).frame(width: 48)
                } else {
                    Button("Stop", action: onStop)
                        .buttonStyle(.pk(.destructive))
                }
            }
        }
        .padding(.horizontal, Spacing.xl)
        .padding(.vertical, 12)
        .opacity(route.isActive ? 1 : 0.65)
    }

    private var arrow: some View {
        Text("→").foregroundStyle(Theme.Colors.neutral).accessibilityHidden(true)
    }

    static func color(_ state: String) -> Color {
        switch state {
        case "live": Theme.Colors.statusSuccess
        case "starting", "reconnecting": Theme.Colors.statusWarning
        case "failed": Theme.Colors.statusError
        default: Theme.Colors.statusIdle
        }
    }
}

/// Pick a port and a provider
struct ExposeSheet: View {
    let onStart: (PKDRouteStart) async -> Void

    @Environment(\.dismiss) private var dismiss
    @State private var port = ""
    @State private var via = PKDRouteStart.exposeProviders[0].via
    @State private var starting = false
    /// `[[providers]]` from config.toml, then pkd's built-in ones
    @State private var custom: [String] = []

    /// Providers pkd knows without a config entry
    static let builtinProviders = ["inspectr"]

    private var portNumber: Int? {
        Int(port).flatMap { (1...65535).contains($0) ? $0 : nil }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            SheetTitle(title: "Expose a port", subtitle: "Share a local port. The route keeps running after the app quits.")

            VStack(alignment: .leading, spacing: 6) {
                SectionLabel("Local port")
                TextField("3000", text: $port)
                    .pkField()
                    .font(.system(size: 14, weight: .bold, design: .monospaced))
            }

            VStack(alignment: .leading, spacing: 6) {
                SectionLabel("Through")
                ForEach(PKDRouteStart.exposeProviders, id: \.via) { provider in
                    ChoiceCard(name: provider.title, selected: via == provider.via) { via = provider.via }
                }
                ForEach(custom, id: \.self) { name in
                    ChoiceCard(name: name, signature: "custom", selected: via == "custom:\(name)") { via = "custom:\(name)" }
                }
            }

            SheetFooter(
                actionTitle: "Expose",
                actionDisabled: portNumber == nil || starting,
                onCancel: { dismiss() },
                onAction: {
                    guard let portNumber else { return }
                    starting = true
                    Task {
                        await onStart(.picked(via, port: portNumber))
                        dismiss()
                    }
                }
            )
        }
        .pkSheet(width: 460)
        .task {
            let client = PKDClient()
            let configured = await Task.detached {
                ((try? client.call("config.get", [String: String](), as: PKDProvidersConfig.self))?.providers ?? []).map(\.name)
            }.value
            custom = configured + Self.builtinProviders.filter { !configured.contains($0) }
        }
    }
}
