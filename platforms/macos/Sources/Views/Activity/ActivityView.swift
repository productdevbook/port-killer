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

    /// Events grouped by calendar day, newest first
    private var days: [(day: Date, events: [PKDEvent])] {
        let grouped = Dictionary(grouping: events) { Calendar.current.startOfDay(for: $0.date) }
        return grouped.map { (day: $0.key, events: $0.value) }.sorted { $0.day > $1.day }
    }

    private func dayTitle(_ day: Date) -> String {
        if Calendar.current.isDateInToday(day) { return "Today" }
        if Calendar.current.isDateInYesterday(day) { return "Yesterday" }
        return day.formatted(.dateTime.weekday(.wide).month().day())
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            PageHeader(title: "Activity") {
                PKSearchField(prompt: "Filter: :3000, process", text: $search, width: 280)
                Button {
                    Task { await appState.refreshActivity() }
                } label: {
                    Image(systemName: "arrow.clockwise")
                }
                .buttonStyle(.pk(.secondary, height: 32))
                .help("Reload")
            }

            HStack(spacing: 6) {
                ForEach(Kind.allCases) { option in
                    FilterPill(label: option.rawValue, selected: kind == option) { kind = option }
                }
            }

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
                ScrollView {
                    VStack(alignment: .leading, spacing: 6) {
                        ForEach(days, id: \.day) { group in
                            Text(dayTitle(group.day))
                                .font(.system(size: 12, weight: .bold))
                                .foregroundStyle(Theme.Colors.muted)
                                .padding(.horizontal, 4)
                                .padding(.top, 8)
                            PageCard {
                                VStack(spacing: 0) {
                                    ForEach(Array(group.events.enumerated()), id: \.element.id) { index, event in
                                        if index > 0 { Divider().overlay(Theme.Colors.divider) }
                                        ActivityRow(event: event)
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        .padding(.horizontal, 22)
        .padding(.vertical, 18)
        .background(Theme.Colors.surfaceWindow)
        .task { await appState.refreshActivity() }
    }
}

/// Filter pill: height 30, radius 15; selected = ink fill, inverted text.
struct FilterPill: View {
    let label: String
    let selected: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Text(label)
                .font(.system(size: 12, weight: .semibold))
                .foregroundStyle(selected ? Theme.Colors.onInk : Theme.Colors.ink)
                .padding(.horizontal, 12)
                .frame(height: 30)
                .background(Capsule().fill(selected ? Theme.Colors.ink : Theme.Colors.surfaceCard))
                .overlay(Capsule().strokeBorder(selected ? Theme.Colors.ink : Theme.Colors.border, lineWidth: 1))
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}

struct ActivityRow: View {
    let event: PKDEvent

    var body: some View {
        HStack(spacing: 14) {
            Text(event.date, format: .dateTime.hour().minute())
                .font(.system(size: 12, weight: .medium, design: .monospaced))
                .foregroundStyle(Theme.Colors.muted)
                .frame(width: 44, alignment: .leading)
                .help(event.date.formatted(date: .abbreviated, time: .standard))

            KindBadge(text: Self.label(event.kind), colors: Self.colors(event.kind))
                .frame(width: 74)

            // pkd's text already leads with the port
            Text(event.text)
                .font(.system(size: 13))
                .lineLimit(2)
                .frame(maxWidth: .infinity, alignment: .leading)

            Text(event.process ?? "")
                .font(.system(size: 12, weight: .medium, design: .monospaced))
                .foregroundStyle(Theme.Colors.chipLocal.fg)
                .lineLimit(1)
                .frame(width: 110, alignment: .leading)

            Text(event.actorLabel ?? "")
                .font(.system(size: 12))
                .foregroundStyle(Theme.Colors.muted)
                .lineLimit(1)
                .frame(width: 100, alignment: .trailing)
        }
        .padding(.horizontal, Spacing.xl)
        .padding(.vertical, 11)
    }

    static func label(_ kind: String) -> String {
        switch kind {
        case "opened": "open"
        case "closed": "close"
        case "killed": "kill"
        default: kind
        }
    }

    static func colors(_ kind: String) -> ChipColors {
        switch kind {
        case "opened": Theme.Colors.kindOpen
        case "closed": Theme.Colors.kindClose
        case "killed", "crashed": Theme.Colors.kindCrash
        case "clash": Theme.Colors.kindClash
        case "rule": Theme.Colors.kindRule
        case "route": Theme.Colors.kindRoute
        default: Theme.Colors.kindClose
        }
    }
}
