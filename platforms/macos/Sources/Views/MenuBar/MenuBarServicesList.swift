/// MenuBarServicesList - the popover's body when pkd answers
///
/// Services grouped by project, as the Services page shows them: a project
/// line (name, mono meta, Stop), then one card per service with a kind tile,
/// name and sub line, and route chips (local, public, tailnet, cluster).

import SwiftUI

struct MenuBarServicesList: View {
    @Bindable var state: AppState
    let searchText: String
    let onShowAllPorts: () -> Void

    @State private var stopping: Set<String> = []

    private var groups: [PKDInventory.Group] {
        let needle = searchText.trimmingCharacters(in: .whitespaces).lowercased()
        let groups = state.services.grouped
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
        ScrollView {
            VStack(alignment: .leading, spacing: Spacing.lg) {
                ForEach(groups) { group in
                    section(group)
                }
                if groups.isEmpty {
                    Text("Nothing matches")
                        .font(.system(size: 12))
                        .foregroundStyle(Theme.Colors.muted)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 30)
                }

                Button(action: onShowAllPorts) {
                    HStack {
                        Text("All \(state.ports.count) ports, incl. system and root")
                            .font(.system(size: 12))
                            .foregroundStyle(Theme.Colors.ink)
                        Spacer()
                        Text("⌘A")
                            .font(.system(size: 11, weight: .medium, design: .monospaced))
                            .foregroundStyle(Theme.Colors.muted)
                    }
                    .padding(.horizontal, 10)
                    .frame(minHeight: 40)
                    .background(RoundedRectangle(cornerRadius: 9).fill(Theme.Colors.surfaceCard))
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .keyboardShortcut("a", modifiers: .command)
            }
            .padding(.horizontal, Spacing.lg)
            .padding(.bottom, Spacing.md)
        }
        .frame(height: 400)
    }

    @ViewBuilder
    private func section(_ group: PKDInventory.Group) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                Text(group.project?.name ?? "Other")
                    .font(.system(size: 13, weight: .bold))
                let meta = [group.project?.root?.abbreviatingHome, group.project?.branch]
                    .compactMap { $0 }
                    .joined(separator: " · ")
                if !meta.isEmpty {
                    Text(meta)
                        .font(.system(size: 11, weight: .medium, design: .monospaced))
                        .foregroundStyle(Theme.Colors.muted)
                        .lineLimit(1)
                        .truncationMode(.middle)
                }
                Spacer(minLength: 0)
                if let project = group.project {
                    Button("Stop") {
                        stop(project.id, .project(project.id))
                    }
                    .buttonStyle(.plain)
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(Theme.Colors.danger)
                    .disabled(stopping.contains(project.id))
                    .help("Stop every service of \(project.name)")
                }
            }
            .padding(.horizontal, 2)

            ForEach(group.services) { service in
                card(service)
            }
        }
    }

    private func card(_ service: PKDService) -> some View {
        let routes = state.routes.filter { $0.isActive && service.ports.contains($0.spec.localPort) }
        return VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                Text(Self.kind(service))
                    .font(.system(size: 10, weight: .bold, design: .monospaced))
                    .foregroundStyle(Theme.Colors.chipLocal.fg)
                    .frame(width: 26, height: 26)
                    .background(RoundedRectangle(cornerRadius: 7).fill(Theme.Colors.sidebarSelected))
                VStack(alignment: .leading, spacing: 0) {
                    Text(service.name)
                        .font(.system(size: 13, weight: .semibold))
                        .lineLimit(1)
                    Text(Self.sub(service))
                        .font(.system(size: 11))
                        .foregroundStyle(Theme.Colors.muted)
                        .lineLimit(1)
                }
                Spacer(minLength: 0)
                if stopping.contains(service.id) {
                    ProgressView().controlSize(.small)
                } else {
                    Button {
                        stop(service.id, .service(service.id))
                    } label: {
                        Image(systemName: "stop.fill")
                            .font(.system(size: 9))
                            .foregroundStyle(Theme.Colors.muted)
                            .frame(width: 22, height: 22)
                    }
                    .buttonStyle(.plain)
                    .help("Stop \(service.name)")
                }
            }

            FlowChips {
                ForEach(service.ports, id: \.self) { RouteChip(label: "localhost:\($0)") }
                ForEach(routes) { route in
                    RouteChip(label: Self.routeLabel(route), kind: route.chipKind)
                }
            }
        }
        .padding(10)
        .background(RoundedRectangle(cornerRadius: Radius.inner).fill(Theme.Colors.surfaceCard))
        .overlay(RoundedRectangle(cornerRadius: Radius.inner).strokeBorder(Theme.Colors.border.opacity(0.6), lineWidth: 1))
    }

    private func stop(_ key: String, _ params: PKDKillParams) {
        stopping.insert(key)
        Task {
            _ = await state.stop(params)
            stopping.remove(key)
        }
    }

    static func kind(_ service: PKDService) -> String {
        if service.source.kind == "docker" { return "DK" }
        switch service.runtime {
        case "node": return "JS"
        case "python": return "PY"
        case "java": return "JV"
        case "ruby": return "RB"
        case "unknown", "": return "··"
        default: return String(service.runtime.prefix(2)).uppercased()
        }
    }

    static func sub(_ service: PKDService) -> String {
        var parts: [String] = []
        if service.source.kind == "docker" {
            parts.append(["docker", service.source.image].compactMap { $0 }.joined(separator: " · "))
        } else if service.runtime != "unknown" {
            parts.append(service.runtime)
        }
        if service.rssBytes > 0 {
            parts.append(ByteCountFormatter.string(fromByteCount: service.rssBytes, countStyle: .memory))
        }
        return parts.joined(separator: " · ")
    }

    static func routeLabel(_ route: PKDRoute) -> String {
        if let address = route.address {
            return address.replacingOccurrences(of: "https://", with: "").replacingOccurrences(of: "http://", with: "")
        }
        return route.provider
    }
}

/// Wraps chips onto several lines.
struct FlowChips<Content: View>: View {
    @ViewBuilder var content: Content

    var body: some View {
        FlowLayout(spacing: 4) { content }
    }
}

struct FlowLayout: Layout {
    var spacing: CGFloat = 4

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        arrange(proposal.width ?? 300, subviews).size
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let result = arrange(bounds.width, subviews)
        for (index, origin) in result.origins.enumerated() {
            subviews[index].place(at: CGPoint(x: bounds.minX + origin.x, y: bounds.minY + origin.y), proposal: .unspecified)
        }
    }

    private func arrange(_ width: CGFloat, _ subviews: Subviews) -> (size: CGSize, origins: [CGPoint]) {
        var origins: [CGPoint] = []
        var x: CGFloat = 0
        var y: CGFloat = 0
        var rowHeight: CGFloat = 0
        var maxX: CGFloat = 0
        for subview in subviews {
            let size = subview.sizeThatFits(.unspecified)
            if x > 0, x + size.width > width {
                x = 0
                y += rowHeight + spacing
                rowHeight = 0
            }
            origins.append(CGPoint(x: x, y: y))
            x += size.width + spacing
            rowHeight = max(rowHeight, size.height)
            maxX = max(maxX, x - spacing)
        }
        return (CGSize(width: maxX, height: y + rowHeight), origins)
    }
}
