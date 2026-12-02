/**
 * ServicesView.swift
 * PortKiller
 *
 * What is running, as pkd sees it: one row per service (a process tree or
 * a container) with all its ports, grouped by project. Stop acts on the
 * whole service, or on every service of a project.
 */

import SwiftUI

struct ServicesView: View {
    @Environment(AppState.self) private var appState

    @State private var search = ""
    @State private var stopping: Set<String> = []
    @State private var failure: String?
    @State private var comparing = false

    private var groups: [PKDInventory.Group] {
        let needle = search.trimmingCharacters(in: .whitespaces).lowercased()
        let groups = appState.services.grouped
        guard !needle.isEmpty else { return groups }
        return groups.compactMap { group in
            let projectMatches = group.project.map { $0.name.lowercased().contains(needle) } ?? false
            let services = projectMatches ? group.services : group.services.filter {
                $0.name.lowercased().contains(needle)
                    || $0.runtime.contains(needle)
                    || $0.ports.contains { String($0).contains(needle) }
            }
            return services.isEmpty ? nil : PKDInventory.Group(project: group.project, services: services)
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.xl) {
            PageHeader(title: "Services") {
                PKSearchField(prompt: "Filter services, ports", text: $search, width: 280)
                Button("Compare…") { comparing = true }
                    .buttonStyle(.pk(.secondary, height: 32))
                    .help("Watch ports side by side under your own load")
                Button {
                    Task { await appState.refreshServices() }
                } label: {
                    Image(systemName: "arrow.clockwise")
                }
                .buttonStyle(.pk(.secondary, height: 32))
                .help("Reload")
            }

            if let failure {
                AlertBanner(icon: "exclamationmark.triangle.fill", title: "Could not stop", message: failure, tint: Theme.Colors.statusError) {
                    Button("Dismiss") { self.failure = nil }
                        .buttonStyle(.pk(.secondary))
                }
                .clipShape(RoundedRectangle(cornerRadius: Radius.card))
            }

            if groups.isEmpty {
                ContentUnavailableView {
                    Label("No Services", systemImage: SidebarItem.services.icon)
                } description: {
                    Text(appState.services.services.isEmpty
                         ? "Dev servers, databases and containers show up here"
                         : "Nothing matches the filter")
                }
                .frame(maxHeight: .infinity)
            } else {
                ScrollView {
                    VStack(spacing: Spacing.xl) {
                        ForEach(groups) { group in
                            projectCard(group)
                        }
                    }
                }
            }
        }
        .padding(.horizontal, 22)
        .padding(.vertical, 18)
        .background(Theme.Colors.surfaceWindow)
        .sheet(isPresented: $comparing) { CompareSheet() }
        .task { await appState.refreshServices() }
    }

    private func projectCard(_ group: PKDInventory.Group) -> some View {
        PageCard {
            VStack(spacing: 0) {
                header(group.project, count: group.services.count)
                ForEach(group.services) { service in
                    Divider().overlay(Theme.Colors.divider)
                    DaemonServiceRow(
                        service: service,
                        routes: appState.routes.filter { $0.isActive && service.ports.contains($0.spec.localPort) },
                        stopping: stopping.contains(service.id)
                    ) {
                        stop(service.id, .service(service.id))
                    }
                }
            }
        }
    }

    @ViewBuilder
    private func header(_ project: PKDProject?, count: Int) -> some View {
        HStack(spacing: 10) {
            Text(project?.name ?? "Other")
                .font(.system(size: 15, weight: .bold))
            let meta = [project?.root?.abbreviatingHome, project?.branch, "\(count) service\(count == 1 ? "" : "s")"]
                .compactMap { $0 }
                .joined(separator: " · ")
            Text(meta)
                .font(.system(size: 12, weight: .medium, design: .monospaced))
                .foregroundStyle(Theme.Colors.muted)
                .lineLimit(1)
                .truncationMode(.middle)
            Spacer()
            if let project, count > 1 {
                Button("Stop") {
                    stop(project.id, .project(project.id))
                }
                .buttonStyle(.pk(.destructive))
                .disabled(stopping.contains(project.id))
            }
        }
        .padding(.horizontal, Spacing.xl)
        .padding(.vertical, Spacing.lg)
    }

    private func stop(_ key: String, _ params: PKDKillParams) {
        stopping.insert(key)
        Task {
            failure = await appState.stop(params)
            stopping.remove(key)
        }
    }
}

struct DaemonServiceRow: View {
    /// "12h", "3m": the largest unit only
    private static let uptime: DateComponentsFormatter = {
        let formatter = DateComponentsFormatter()
        formatter.unitsStyle = .abbreviated
        formatter.maximumUnitCount = 1
        formatter.allowedUnits = [.day, .hour, .minute, .second]
        return formatter
    }()

    let service: PKDService
    var routes: [PKDRoute] = []
    let stopping: Bool
    let onStop: () -> Void

    private var sub: String {
        var parts: [String] = []
        if service.source.kind == "docker" {
            parts.append(["docker", service.source.image].compactMap { $0 }.joined(separator: " · "))
        } else if service.runtime != "unknown" {
            parts.append(service.runtime)
        }
        if service.rssBytes > 0 {
            parts.append(ByteCountFormatter.string(fromByteCount: service.rssBytes, countStyle: .memory))
        }
        if let pid = service.pid { parts.append("pid \(pid)") }
        return parts.joined(separator: " · ")
    }

    var body: some View {
        HStack(spacing: Spacing.lg) {
            StatusDot(color: Theme.Colors.statusSuccess)
                .accessibilityLabel("Running")

            VStack(alignment: .leading, spacing: 1) {
                Text(service.name)
                    .font(.system(size: 14, weight: .semibold))
                    .lineLimit(1)
                Text(sub)
                    .font(.system(size: 12))
                    .foregroundStyle(Theme.Colors.muted)
                    .lineLimit(1)
            }
            .frame(minWidth: 160, maxWidth: .infinity, alignment: .leading)

            Text(service.ports.map { ":\($0)" }.joined(separator: " "))
                .font(.system(size: 14, weight: .bold, design: .monospaced))
                .frame(width: 70, alignment: .leading)

            HStack(spacing: 4) {
                ForEach(service.ports, id: \.self) { RouteChip(label: "localhost:\($0)") }
                ForEach(routes) { route in
                    RouteChip(label: routeLabel(route), kind: route.chipKind)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)

            Text(uptimeText)
                .font(.system(size: 12, weight: .medium, design: .monospaced))
                .foregroundStyle(Theme.Colors.muted)
                .frame(width: 56, alignment: .trailing)

            if stopping {
                ProgressView().controlSize(.small).frame(width: 48)
            } else {
                Button("Stop", action: onStop)
                    .buttonStyle(.pk(.secondary))
            }
        }
        .padding(.horizontal, Spacing.xl)
        .padding(.vertical, 10)
    }

    private var uptimeText: String {
        guard let started = service.startedDate, let text = Self.uptime.string(from: started, to: .now) else { return "—" }
        return text
    }

    private func routeLabel(_ route: PKDRoute) -> String {
        if let address = route.address {
            return address.replacingOccurrences(of: "https://", with: "").replacingOccurrences(of: "http://", with: "")
        }
        return route.provider
    }
}

extension String {
    /// `/Users/me/src/app` → `~/src/app`
    var abbreviatingHome: String {
        (self as NSString).abbreviatingWithTildeInPath
    }
}
