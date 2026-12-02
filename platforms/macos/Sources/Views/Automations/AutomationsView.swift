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
        VStack(alignment: .leading, spacing: Spacing.xl) {
            PageHeader(title: "Automations") {
                Text("Run by the daemon, also while the app is closed")
                    .font(.system(size: 12))
                    .foregroundStyle(Theme.Colors.muted)
                Button("New") {
                    editing = PKDRule(
                        id: "app-\(UUID().uuidString.prefix(8).lowercased())",
                        name: "",
                        when: .opened,
                        then: [.notify(message: nil)]
                    )
                }
                .buttonStyle(.pk(.strong, height: 32))
            }

            if let failure {
                AlertBanner(icon: "exclamationmark.triangle.fill", title: "Not saved", message: failure, tint: Theme.Colors.statusError) {
                    Button("Dismiss") { self.failure = nil }
                        .buttonStyle(.pk(.secondary))
                }
                .clipShape(RoundedRectangle(cornerRadius: Radius.card))
            }

            if appState.rules.isEmpty {
                ContentUnavailableView {
                    Label("No Automations", systemImage: SidebarItem.automations.icon)
                } description: {
                    Text("Get notified when a port opens, stop idle dev servers, call a webhook…")
                }
                .frame(maxHeight: .infinity)
            } else {
                ScrollView {
                    VStack(spacing: Spacing.lg) {
                        ForEach(appState.rules) { rule in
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
                    }
                }
            }
        }
        .padding(.horizontal, 22)
        .padding(.vertical, 18)
        .background(Theme.Colors.surfaceWindow)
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
        PageCard {
            VStack(alignment: .leading, spacing: 12) {
                HStack(spacing: 10) {
                    Text(rule.name.isEmpty ? rule.id : rule.name)
                        .font(.system(size: 14, weight: .bold))
                    if rule.isFromAppSettings {
                        Text("from Settings")
                            .font(.system(size: 11, weight: .medium))
                            .foregroundStyle(Theme.Colors.muted)
                            .padding(.horizontal, 7)
                            .frame(height: 20)
                            .background(RoundedRectangle(cornerRadius: 5).fill(Theme.Colors.surfaceField))
                    }
                    Spacer()
                    Text(rule.enabled ? "On" : "Off")
                        .font(.system(size: 11, weight: .medium, design: .monospaced))
                        .foregroundStyle(rule.enabled ? Theme.Colors.statusSuccess : Theme.Colors.muted)
                    Toggle("Enabled", isOn: Binding(get: { rule.enabled }, set: onToggle))
                        .toggleStyle(.switch)
                        .labelsHidden()
                        .controlSize(.small)
                        .disabled(rule.isFromAppSettings)
                        .help(rule.isFromAppSettings ? "Change this under Watched ports or Auto-kill in Settings" : "")
                }
                block("When", Theme.Colors.ruleWhen, [rule.when.summary])
                if !rule.conditions.isEmpty {
                    block("If", Theme.Colors.ruleIf, rule.conditions.map(\.summary))
                }
                block("Then", Theme.Colors.ruleThen, rule.then.map(\.summary))
            }
            .padding(.horizontal, Spacing.xl)
            .padding(.vertical, 14)
        }
        .opacity(rule.enabled ? 1 : 0.65)
    }

    private func block(_ label: String, _ color: Color, _ parts: [String]) -> some View {
        HStack(alignment: .center, spacing: 10) {
            Text(label.uppercased())
                .font(.system(size: 11, weight: .bold, design: .monospaced))
                .tracking(0.9)
                .foregroundStyle(color)
                .frame(width: 44, alignment: .leading)
            HStack(spacing: 8) {
                ForEach(Array(parts.enumerated()), id: \.offset) { _, part in
                    Text(part)
                        .font(.system(size: 13))
                        .lineLimit(1)
                        .padding(.horizontal, 12)
                        .frame(height: 30)
                        .background(RoundedRectangle(cornerRadius: 8).fill(Theme.Colors.surfaceField))
                        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(Theme.Colors.border, lineWidth: 1))
                }
            }
        }
    }
}
