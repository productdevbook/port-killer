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
            HStack(spacing: 12) {
                TextField("Type a page, a port or an action…", text: $query)
                    .textFieldStyle(.plain)
                    .font(.system(size: 20))
                    .focused($focused)
                    .onSubmit { run(at: selection) }
                    .onChange(of: query) { selection = 0 }
            }
            .padding(.horizontal, 20)
            .frame(height: 60)

            Divider().overlay(Theme.Colors.border)

            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 2) {
                        let rows = Array(items.enumerated())
                        ForEach(rows, id: \.element.id) { index, item in
                            if index == 0 || section(item) != section(rows[index - 1].element) {
                                SectionLabel(section(item))
                                    .padding(.horizontal, 12)
                                    .padding(.top, 10)
                                    .padding(.bottom, 4)
                            }
                            row(item, selected: index == selection)
                                .id(item.id)
                                .contentShape(Rectangle())
                                .onTapGesture { run(at: index) }
                        }
                    }
                    .padding(8)
                }
                .onChange(of: selection) { _, index in
                    if items.indices.contains(index) { proxy.scrollTo(items[index].id) }
                }
            }

            Divider().overlay(Theme.Colors.border)

            HStack(spacing: 18) {
                hint("⏎", "run")
                hint("↑↓", "move")
                hint("esc", "close")
                Spacer()
                Text("Same verbs as pk")
                    .font(.system(size: 12))
                    .foregroundStyle(Theme.Colors.muted)
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 10)
        }
        .frame(width: 640, height: 460)
        .background(Theme.Colors.surfaceWindow)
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
        .sheet(isPresented: Binding(get: { confirmKill != nil }, set: { if !$0 { confirmKill = nil } })) {
            if let port = confirmKill {
                ConfirmStopSheet(port: port) { mode in
                    Task {
                        switch mode {
                        case .graceful: await appState.killPort(port)
                        case .force: await appState.killPort(port, force: true)
                        case .deep: await appState.killPortDeep(port)
                        }
                    }
                    dismiss()
                }
            }
        }
    }

    private func section(_ item: PaletteItem) -> String {
        switch item.action {
        case .go, .refresh: "Pages and actions"
        case .show(let port), .kill(let port), .share(let port), .open(let port): ":\(String(port.port)) \(port.processName)"
        }
    }

    private func hint(_ key: String, _ text: String) -> some View {
        HStack(spacing: 5) {
            Text(key).font(.system(size: 12, weight: .bold, design: .monospaced)).foregroundStyle(Theme.Colors.chipLocal.fg)
            Text(text).font(.system(size: 12)).foregroundStyle(Theme.Colors.muted)
        }
    }

    private func row(_ item: PaletteItem, selected: Bool) -> some View {
        HStack(spacing: 12) {
            Image(systemName: item.icon)
                .frame(width: 18)
                .foregroundStyle(Theme.Colors.muted)
            VStack(alignment: .leading, spacing: 2) {
                Text(item.title)
                    .font(.system(size: 14, weight: .medium))
                if let subtitle = item.subtitle {
                    Text(subtitle)
                        .font(.system(size: 12))
                        .foregroundStyle(Theme.Colors.muted)
                }
            }
            Spacer()
        }
        .padding(.horizontal, 12)
        .frame(minHeight: 46)
        .background(RoundedRectangle(cornerRadius: 9).fill(selected ? Theme.Colors.sidebarSelected : .clear))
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
