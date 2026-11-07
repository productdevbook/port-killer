/**
 * AutomationsView.swift
 * PortKiller
 *
 * pkd's automations: when a port opens or closes (or on a timer), if the
 * conditions hold, notify, kill, call a webhook or run a command. They run
 * in pkd, so they work with the app closed. Rules made from the Watched
 * and Auto-kill settings are shown but edited there.
 */

import SwiftUI

struct AutomationsView: View {
    @Environment(AppState.self) private var appState

    @State private var editing: PKDRule?
    @State private var failure: String?

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: Spacing.md) {
                Text("Run by the daemon, also while the app is closed")
                    .textStyle(.rowSubtitle)
                    .foregroundStyle(.secondary)

                Spacer()

                Button {
                    editing = PKDRule(
                        id: "app-\(UUID().uuidString.prefix(8).lowercased())",
                        name: "",
                        when: .opened,
                        then: [.notify(message: nil)]
                    )
                } label: {
                    Label("New Automation", systemImage: "plus")
                }
            }
            .padding(Spacing.lg)

            if let failure {
                AlertBanner(icon: "exclamationmark.triangle.fill", title: "Not saved", message: failure, tint: Theme.Colors.statusError) {
                    Button("Dismiss") { self.failure = nil }
                }
            }

            Divider()

            if appState.rules.isEmpty {
                ContentUnavailableView {
                    Label("No Automations", systemImage: SidebarItem.automations.icon)
                } description: {
                    Text("Get notified when a port opens, stop idle dev servers, call a webhook…")
                }
                .frame(maxHeight: .infinity)
            } else {
                List(appState.rules) { rule in
                    AutomationRow(rule: rule, onToggle: { enabled in
                        save { rules in
                            if let i = rules.firstIndex(where: { $0.id == rule.id }) { rules[i].enabled = enabled }
                        }
                    })
                    .contextMenu {
                        if !rule.isFromAppSettings {
                            Button("Edit…") { editing = rule }
                            Button("Delete", role: .destructive) {
                                save { $0.removeAll { $0.id == rule.id } }
                            }
                        }
                    }
                    .onTapGesture(count: 2) {
                        if !rule.isFromAppSettings { editing = rule }
                    }
                }
                .listStyle(.inset)
            }
        }
        .sheet(item: $editing) { rule in
            RuleEditor(rule: rule) { edited in
                save { rules in
                    if let i = rules.firstIndex(where: { $0.id == edited.id }) {
                        rules[i] = edited
                    } else {
                        rules.append(edited)
                    }
                }
            }
        }
        .task { await appState.refreshRules() }
    }

    private func save(_ change: (inout [PKDRule]) -> Void) {
        var rules = appState.rules
        change(&rules)
        Task { failure = await appState.saveRules(rules) }
    }
}

struct AutomationRow: View {
    let rule: PKDRule
    let onToggle: (Bool) -> Void

    var body: some View {
        HStack(spacing: Spacing.lg) {
            VStack(alignment: .leading, spacing: Spacing.xxs) {
                HStack(spacing: Spacing.sm) {
                    Text(rule.name.isEmpty ? rule.id : rule.name)
                        .textStyle(.rowTitle)
                    if rule.isFromAppSettings {
                        Badge(text: "from Settings", color: .secondary)
                    }
                }
                Text(rule.summary)
                    .textStyle(.rowSubtitle)
                    .foregroundStyle(.secondary)
                    .lineLimit(2)
            }

            Spacer()

            Toggle("Enabled", isOn: Binding(get: { rule.enabled }, set: onToggle))
                .toggleStyle(.switch)
                .labelsHidden()
                .controlSize(.small)
                .disabled(rule.isFromAppSettings)
                .help(rule.isFromAppSettings ? "Change this under Watched ports or Auto-kill in Settings" : "")
        }
        .padding(.vertical, Spacing.xxs)
        .opacity(rule.enabled ? 1 : 0.6)
    }
}
