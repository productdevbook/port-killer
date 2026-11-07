/**
 * CommandPalette.swift
 * PortKiller
 *
 * ⌘K: type to jump to a page or act on a port (show, kill, share, open)
 * without the mouse. ↑/↓ move, Return runs, Esc closes.
 */

import AppKit
import Defaults
import SwiftUI

/// One thing the palette can do
struct PaletteItem: Identifiable {
    enum Action {
        case go(SidebarItem)
        case show(PortInfo)
        case kill(PortInfo)
        case share(PortInfo)
        case open(PortInfo)
        case refresh
    }

    let id: String
    let title: String
    let subtitle: String?
    let icon: String
    let action: Action

    /// Every word of the query appears in the title or subtitle
    func matches(_ query: String) -> Bool {
        let haystack = "\(title) \(subtitle ?? "")".lowercased()
        return query.lowercased().split(separator: " ").allSatisfy { haystack.contains($0) }
    }

    /// Pages first, then one group of actions per listening port
    @MainActor
    static func all(for state: AppState) -> [PaletteItem] {
        var pages: [SidebarItem] = [.allPorts, .favorites, .watched]
        if state.daemonAvailable {
            pages += [.services, .routes, .automations, .activity]
        }
        pages += [.kubernetesPortForward, .cloudflareTunnels, .settings]
        var items = pages.map {
            PaletteItem(id: "go-\($0.id)", title: "Go to \($0.title)", subtitle: nil, icon: $0.icon, action: .go($0))
        }
        items.append(PaletteItem(id: "refresh", title: "Refresh Ports", subtitle: nil, icon: "arrow.clockwise", action: .refresh))

        var seen = Set<String>()
        for port in state.ports.sorted(by: { $0.port < $1.port }) where port.isActive && seen.insert(port.id).inserted {
            let name = ":\(port.port) \(port.processName)"
            let pid = "pid \(port.pid)"
            items += [
                PaletteItem(id: "show-\(port.id)", title: "Show \(name)", subtitle: pid, icon: "info.circle", action: .show(port)),
                PaletteItem(id: "kill-\(port.id)", title: "Kill \(name)", subtitle: pid, icon: "xmark.circle", action: .kill(port)),
                PaletteItem(id: "open-\(port.id)", title: "Open \(name) in Browser", subtitle: "http://localhost:\(port.port)", icon: "safari", action: .open(port)),
                PaletteItem(id: "share-\(port.id)", title: "Share \(name) via Cloudflare", subtitle: "quick tunnel, URL copied", icon: "globe", action: .share(port)),
            ]
        }
        return items
    }
}

struct CommandPalette: View {
    @Environment(AppState.self) private var appState
    @Environment(\.dismiss) private var dismiss

    @State private var query = ""
    @State private var selection = 0
    @State private var confirmKill: PortInfo?
    @FocusState private var focused: Bool

    private var items: [PaletteItem] {
        let all = PaletteItem.all(for: appState)
        let query = query.trimmingCharacters(in: .whitespaces)
        let matched = query.isEmpty ? all : all.filter { $0.matches(query) }
        return Array(matched.prefix(50))
    }

    var body: some View {
        VStack(spacing: 0) {
            TextField("Type a page, a port or an action…", text: $query)
                .textFieldStyle(.plain)
                .font(.title3)
                .padding(Spacing.lg)
                .focused($focused)
                .onSubmit { run(at: selection) }
                .onChange(of: query) { selection = 0 }

            Divider()

            ScrollViewReader { proxy in
                List {
                    ForEach(Array(items.enumerated()), id: \.element.id) { index, item in
                        row(item, selected: index == selection)
                            .id(item.id)
                            .contentShape(Rectangle())
                            .onTapGesture { run(at: index) }
                    }
                }
                .listStyle(.plain)
                .onChange(of: selection) { _, index in
                    if items.indices.contains(index) { proxy.scrollTo(items[index].id) }
                }
            }
        }
        .frame(width: 560, height: 380)
        .onAppear { focused = true }
        .onKeyPress(.downArrow) {
            selection = min(selection + 1, max(items.count - 1, 0))
            return .handled
        }
        .onKeyPress(.upArrow) {
            selection = max(selection - 1, 0)
            return .handled
        }
        .onKeyPress(.escape) {
            dismiss()
            return .handled
        }
        .confirmationDialog("Kill Process", isPresented: Binding(get: { confirmKill != nil }, set: { if !$0 { confirmKill = nil } })) {
            Button("Kill Process", role: .destructive) {
                if let port = confirmKill { kill(port) }
            }
            Button("Cancel", role: .cancel) {}
        } message: {
            if let port = confirmKill {
                Text("Kill \(port.processName) on port \(String(port.port))?")
            }
        }
    }

    private func row(_ item: PaletteItem, selected: Bool) -> some View {
        HStack(spacing: Spacing.lg) {
            Image(systemName: item.icon)
                .frame(width: Sizing.statusDot * 2)
                .foregroundStyle(.secondary)
            Text(item.title)
                .textStyle(.rowTitle)
            Spacer()
            if let subtitle = item.subtitle {
                Text(subtitle)
                    .textStyle(.metadata)
                    .foregroundStyle(.secondary)
            }
        }
        .padding(.vertical, Spacing.xs)
        .padding(.horizontal, Spacing.sm)
        .background(RoundedRectangle(cornerRadius: Radius.sm).fill(selected ? Theme.Colors.selected : .clear))
    }

    private func run(at index: Int) {
        guard items.indices.contains(index) else { return }
        switch items[index].action {
        case .go(let page):
            appState.selectedSidebarItem = page
        case .show(let port):
            appState.selectedSidebarItem = .allPorts
            appState.selectedPortID = port.id
        case .kill(let port):
            if Defaults[.skipKillConfirmation] {
                kill(port)
            } else {
                confirmKill = port
                return
            }
        case .share(let port):
            appState.tunnelManager.startTunnel(for: port.port, portInfoId: port.id)
        case .open(let port):
            if let url = URL(string: "http://localhost:\(port.port)") { NSWorkspace.shared.open(url) }
        case .refresh:
            Task { await appState.refreshManually() }
        }
        dismiss()
    }

    private func kill(_ port: PortInfo) {
        Task { await appState.killPort(port) }
        dismiss()
    }
}
