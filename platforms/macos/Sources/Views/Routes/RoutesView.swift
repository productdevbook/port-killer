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

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: Spacing.md) {
                Text("\(appState.routes.filter(\.isActive).count) running")
                    .textStyle(.rowSubtitle)
                    .foregroundStyle(.secondary)

                Spacer()

                Button {
                    showExpose = true
                } label: {
                    Label("Expose Port", systemImage: "plus")
                }

                Button {
                    Task { await appState.refreshRoutes() }
                } label: {
                    Image(systemName: "arrow.clockwise")
                }
                .help("Reload")
            }
            .padding(Spacing.lg)

            if let failure {
                AlertBanner(icon: "exclamationmark.triangle.fill", title: "Route failed", message: failure, tint: Theme.Colors.statusError) {
                    Button("Dismiss") { self.failure = nil }
                }
            }

            Divider()

            if appState.routes.isEmpty {
                ContentUnavailableView {
                    Label("No Routes", systemImage: SidebarItem.routes.icon)
                } description: {
                    Text("Share a local port through Cloudflare, Tailscale or ngrok, or bring a Kubernetes service to localhost with `pk forward`")
                } actions: {
                    Button("Expose Port") { showExpose = true }
                }
                .frame(maxHeight: .infinity)
            } else {
                List(appState.routes) { route in
                    RouteRow(route: route, stopping: stopping.contains(route.id)) {
                        stopping.insert(route.id)
                        Task {
                            failure = await appState.stopRoute(route.id)
                            stopping.remove(route.id)
                        }
                    }
                }
                .listStyle(.inset)
            }
        }
        .sheet(isPresented: $showExpose) {
            ExposeSheet { start in
                failure = await appState.startRoute(start)
            }
        }
        .task { await appState.refreshRoutes() }
    }
}

struct RouteRow: View {
    let route: PKDRoute
    let stopping: Bool
    let onStop: () -> Void

    var body: some View {
        HStack(spacing: Spacing.lg) {
            Image(systemName: route.isInbound ? "arrow.down.left" : "arrow.up.right")
                .foregroundStyle(.secondary)
                .frame(width: Sizing.statusDot * 2)

            VStack(alignment: .leading, spacing: Spacing.xxs) {
                HStack(spacing: Spacing.sm) {
                    Text(verbatim: ":\(route.spec.localPort)")
                        .textStyle(.portNumber)
                    Text(route.provider)
                        .textStyle(.rowTitle)
                    Badge(text: route.state, color: Self.color(route.state))
                }
                if let detail = route.error ?? route.reason {
                    Text(detail)
                        .textStyle(.rowSubtitle)
                        .foregroundStyle(route.error != nil ? Theme.Colors.statusError : .secondary)
                        .lineLimit(2)
                } else if let address = route.address {
                    if let url = URL(string: address), url.scheme?.hasPrefix("http") == true {
                        Link(address, destination: url)
                            .textStyle(.rowSubtitle)
                    } else {
                        Text(address)
                            .textStyle(.rowSubtitle)
                            .textSelection(.enabled)
                    }
                }
            }

            Spacer()

            if let address = route.address, route.isActive {
                Button {
                    ClipboardService.copy(address)
                } label: {
                    Image(systemName: "doc.on.doc")
                }
                .buttonStyle(.borderless)
                .help("Copy address")
            }

            if route.isActive {
                if stopping {
                    ProgressView()
                        .controlSize(.small)
                } else {
                    Button("Stop", action: onStop)
                        .controlSize(.small)
                }
            }
        }
        .padding(.vertical, Spacing.xxs)
        .opacity(route.isActive ? 1 : 0.6)
    }

    static func color(_ state: String) -> Color {
        switch state {
        case "live": Theme.Colors.statusSuccess
        case "starting", "reconnecting": Theme.Colors.statusWarning
        case "failed": Theme.Colors.statusError
        default: .secondary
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
        Form {
            TextField("Local port", text: $port)
            Picker("Through", selection: $via) {
                ForEach(PKDRouteStart.exposeProviders, id: \.via) { provider in
                    Text(provider.title).tag(provider.via)
                }
                ForEach(custom, id: \.self) { name in
                    Text(name).tag("custom:\(name)")
                }
            }
        }
        .task {
            let client = PKDClient()
            let configured = await Task.detached {
                ((try? client.call("config.get", [String: String](), as: PKDProvidersConfig.self))?.providers ?? []).map(\.name)
            }.value
            custom = configured + Self.builtinProviders.filter { !configured.contains($0) }
        }
        .formStyle(.grouped)
        .frame(width: 360)
        .toolbar {
            ToolbarItem(placement: .cancellationAction) {
                Button("Cancel") { dismiss() }
            }
            ToolbarItem(placement: .confirmationAction) {
                Button("Expose") {
                    guard let portNumber else { return }
                    starting = true
                    Task {
                        await onStart(.picked(via, port: portNumber))
                        dismiss()
                    }
                }
                .disabled(portNumber == nil || starting)
            }
        }
    }
}
