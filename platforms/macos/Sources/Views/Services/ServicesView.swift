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
        VStack(spacing: 0) {
            HStack(spacing: Spacing.md) {
                Text("\(appState.services.services.count) services")
                    .textStyle(.rowSubtitle)
                    .foregroundStyle(.secondary)

                Spacer()

                TextField("Filter", text: $search)
                    .textFieldStyle(.roundedBorder)
                    .frame(maxWidth: 200)

                Button("Compare…") { comparing = true }
                    .help("Watch ports side by side under your own load")

                Button {
                    Task { await appState.refreshServices() }
                } label: {
                    Image(systemName: "arrow.clockwise")
                }
                .help("Reload")
            }
            .padding(Spacing.lg)

            if let failure {
                AlertBanner(icon: "exclamationmark.triangle.fill", title: "Could not stop", message: failure, tint: Theme.Colors.statusError) {
                    Button("Dismiss") { self.failure = nil }
                }
            }

            Divider()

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
                List {
                    ForEach(groups) { group in
                        Section {
                            ForEach(group.services) { service in
                                DaemonServiceRow(service: service, stopping: stopping.contains(service.id)) {
                                    stop(service.id, .service(service.id))
                                }
                            }
                        } header: {
                            header(group.project, count: group.services.count)
                        }
                    }
                }
                .listStyle(.inset)
            }
        }
        .sheet(isPresented: $comparing) { CompareSheet() }
        .task { await appState.refreshServices() }
    }

    @ViewBuilder
    private func header(_ project: PKDProject?, count: Int) -> some View {
        HStack(spacing: Spacing.sm) {
            Text(project?.name ?? "Other")
                .textStyle(.sectionTitle)
            if let branch = project?.branch {
                Badge(text: branch, color: Theme.Colors.link)
            }
            if let root = project?.root {
                Text(root.abbreviatingHome)
                    .textStyle(.footnote)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .truncationMode(.middle)
            }
            Spacer()
            if let project, count > 1 {
                Button("Stop All") {
                    stop(project.id, .project(project.id))
                }
                .controlSize(.small)
                .disabled(stopping.contains(project.id))
            }
        }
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
    let stopping: Bool
    let onStop: () -> Void

    var body: some View {
        HStack(spacing: Spacing.lg) {
            VStack(alignment: .leading, spacing: Spacing.xxs) {
                HStack(spacing: Spacing.sm) {
                    Text(service.name)
                        .textStyle(.rowTitle)
                    if service.runtime != "unknown" {
                        Badge(text: service.runtime, color: .secondary)
                    }
                    if service.source.kind == "docker" {
                        Badge(text: "docker", color: Theme.Colors.link)
                    }
                }
                HStack(spacing: Spacing.sm) {
                    Text(service.ports.map { ":\($0)" }.joined(separator: " "))
                        .textStyle(.metadata)
                    if service.rssBytes > 0 {
                        Text(ByteCountFormatter.string(fromByteCount: service.rssBytes, countStyle: .memory))
                    }
                    if let started = service.startedDate, let uptime = Self.uptime.string(from: started, to: .now) {
                        Text("up \(uptime)")
                    }
                    if let pid = service.pid {
                        Text(verbatim: "pid \(pid)")
                    }
                }
                .textStyle(.rowSubtitle)
                .foregroundStyle(.secondary)
            }

            Spacer()

            if stopping {
                ProgressView()
                    .controlSize(.small)
            } else {
                Button("Stop", action: onStop)
                    .controlSize(.small)
            }
        }
        .padding(.vertical, Spacing.xxs)
    }
}

extension String {
    /// `/Users/me/src/app` → `~/src/app`
    var abbreviatingHome: String {
        (self as NSString).abbreviatingWithTildeInPath
    }
}
