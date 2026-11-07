/**
 * ActivityView.swift
 * PortKiller
 *
 * pkd's activity log: what opened, closed or was killed, by whom, and
 * which automations ran. Newest first, filterable by kind or text.
 */

import SwiftUI

struct ActivityView: View {
    @Environment(AppState.self) private var appState

    @State private var kind: Kind = .all
    @State private var search = ""

    enum Kind: String, CaseIterable, Identifiable {
        case all = "All"
        case ports = "Ports"
        case kills = "Kills"
        case automations = "Automations"
        case routes = "Routes"

        var id: String { rawValue }

        func includes(_ event: PKDEvent) -> Bool {
            switch self {
            case .all: true
            case .ports: event.kind == "opened" || event.kind == "closed" || event.kind == "clash"
            case .kills: event.kind == "killed"
            case .automations: event.kind == "rule" || event.actor.type == "automation"
            case .routes: event.kind == "route"
            }
        }
    }

    private var events: [PKDEvent] {
        let needle = search.trimmingCharacters(in: .whitespaces).lowercased()
        return appState.activity.filter { event in
            guard kind.includes(event) else { return false }
            guard !needle.isEmpty else { return true }
            return event.text.lowercased().contains(needle)
                || (event.process?.lowercased().contains(needle) ?? false)
                || event.port.map { String($0).contains(needle) } ?? false
        }
    }

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: Spacing.md) {
                Picker("Kind", selection: $kind) {
                    ForEach(Kind.allCases) { Text($0.rawValue).tag($0) }
                }
                .pickerStyle(.segmented)
                .labelsHidden()
                .fixedSize()

                Spacer()

                TextField("Filter", text: $search)
                    .textFieldStyle(.roundedBorder)
                    .frame(maxWidth: 200)

                Button {
                    Task { await appState.refreshActivity() }
                } label: {
                    Image(systemName: "arrow.clockwise")
                }
                .help("Reload")
            }
            .padding(Spacing.lg)

            Divider()

            if events.isEmpty {
                ContentUnavailableView {
                    Label("No Activity", systemImage: SidebarItem.activity.icon)
                } description: {
                    Text(appState.activity.isEmpty
                         ? "Ports opening, closing and being killed show up here"
                         : "Nothing matches the filter")
                }
                .frame(maxHeight: .infinity)
            } else {
                List(events) { event in
                    ActivityRow(event: event)
                }
                .listStyle(.inset)
            }
        }
        .task { await appState.refreshActivity() }
    }
}

struct ActivityRow: View {
    let event: PKDEvent

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: Spacing.lg) {
            Image(systemName: Self.icon(event.kind))
                .foregroundStyle(Self.color(event.kind))
                .frame(width: Sizing.statusDot * 2)

            VStack(alignment: .leading, spacing: Spacing.xxs) {
                // pkd's text already leads with the port
                Text(event.text)
                    .textStyle(.rowTitle)
                    .lineLimit(2)
                HStack(spacing: Spacing.sm) {
                    if let process = event.process {
                        Text(process)
                    }
                    if let pid = event.pid {
                        Text(verbatim: "pid \(pid)")
                    }
                    if let actor = event.actorLabel {
                        Text(actor)
                    }
                }
                .textStyle(.rowSubtitle)
                .foregroundStyle(.secondary)
            }

            Spacer()

            Text(event.date, format: .dateTime.hour().minute().second())
                .textStyle(.metadata)
                .foregroundStyle(.secondary)
                .help(event.date.formatted(date: .abbreviated, time: .standard))
        }
        .padding(.vertical, Spacing.xxs)
    }

    static func icon(_ kind: String) -> String {
        switch kind {
        case "opened": "arrow.up.circle.fill"
        case "closed": "arrow.down.circle"
        case "killed": "xmark.octagon.fill"
        case "clash": "exclamationmark.triangle.fill"
        case "rule": "bolt.fill"
        case "route": "arrow.triangle.branch"
        default: "circle"
        }
    }

    static func color(_ kind: String) -> Color {
        switch kind {
        case "opened": Theme.Colors.statusSuccess
        case "killed": Theme.Colors.danger
        case "clash": Theme.Colors.statusWarning
        case "rule": Theme.Colors.link
        default: .secondary
        }
    }
}
