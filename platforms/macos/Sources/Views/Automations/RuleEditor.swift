/**
 * RuleEditor.swift
 * PortKiller
 *
 * One automation as a form. Each condition and action is a field that is
 * off when empty, so a rule reads top to bottom: when, if, then.
 */

import SwiftUI

struct RuleEditor: View {
    let onSave: (PKDRule) -> Void

    @Environment(\.dismiss) private var dismiss
    @State private var draft: Draft

    init(rule: PKDRule, onSave: @escaping (PKDRule) -> Void) {
        self.onSave = onSave
        _draft = State(initialValue: Draft(rule))
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            TextField("Automation name", text: $draft.name)
                .textFieldStyle(.plain)
                .font(.system(size: 22, weight: .bold))

            ScrollView {
                VStack(spacing: 12) {
                    FormBlock(label: "When", color: Theme.Colors.ruleWhen) {
                        Picker("Trigger", selection: $draft.trigger) {
                            Text("A port opens").tag(Draft.TriggerKind.opened)
                            Text("A port closes").tag(Draft.TriggerKind.closed)
                            Text("A port is already taken").tag(Draft.TriggerKind.clash)
                            Text("On a timer").tag(Draft.TriggerKind.every)
                        }
                        .labelsHidden()
                        .fixedSize()
                        if draft.trigger == .every {
                            Stepper("Every \(draft.everyMinutes) min", value: $draft.everyMinutes, in: 1...1440)
                                .font(.system(size: 13))
                        }
                    }

                    FormBlock(label: "If", color: Theme.Colors.ruleIf) {
                        field("Ports", text: $draft.ports, prompt: "3000 or 3000-3999")
                        field("Process name contains", text: $draft.process)
                        field("Project", text: $draft.project)
                        HStack(spacing: 8) {
                            field("Idle (min)", text: $draft.idleMinutes)
                            field("Up over (min)", text: $draft.uptimeMinutes)
                            field("Memory (MB)", text: $draft.memoryMegabytes)
                        }
                    }

                    FormBlock(label: "Then", color: Theme.Colors.ruleThen) {
                        Toggle("Notify", isOn: $draft.notify)
                        if draft.notify {
                            field("Message", text: $draft.message, prompt: "Default: what happened")
                        }
                        Toggle("Stop the process", isOn: $draft.kill)
                        if draft.kill {
                            Toggle("Force (no graceful shutdown)", isOn: $draft.force)
                        }
                        field("Webhook URL", text: $draft.webhook, prompt: "https://…")
                        field("Run command", text: $draft.command, prompt: "PK_PORT, PK_PID, PK_EVENT are set")
                    }
                }
            }

            if let problem = draft.problem {
                Text(problem)
                    .font(.system(size: 12))
                    .foregroundStyle(Theme.Colors.statusError)
            }

            SheetFooter(
                actionTitle: "Save",
                actionDisabled: draft.rule == nil,
                onCancel: { dismiss() },
                onAction: {
                    guard let rule = draft.rule else { return }
                    onSave(rule)
                    dismiss()
                }
            )
        }
        .pkSheet(width: 520, height: 640)
    }

    private func field(_ title: String, text: Binding<String>, prompt: String? = nil) -> some View {
        TextField(title, text: text, prompt: prompt.map { Text($0) })
            .pkField()
    }
}

extension RuleEditor {
    /// The form's fields; `rule` is nil until they make a valid rule
    struct Draft {
        enum TriggerKind: Hashable { case opened, closed, clash, every }

        let id: String
        let enabled: Bool
        var name: String
        var trigger: TriggerKind
        var everyMinutes = 10
        var ports = ""
        var process = ""
        var project = ""
        var idleMinutes = ""
        var uptimeMinutes = ""
        var memoryMegabytes = ""
        /// Kept as they were; the form has no field for them
        var runtimes: [PKDRule.Condition] = []
        var notify = false
        var message = ""
        var kill = false
        var force = false
        var webhook = ""
        var command = ""
        var stopRoutes = false

        init(_ rule: PKDRule) {
            id = rule.id
            enabled = rule.enabled
            name = rule.name
            switch rule.when {
            case .opened: trigger = .opened
            case .closed: trigger = .closed
            case .clash: trigger = .clash
            case .every(let minutes):
                trigger = .every
                everyMinutes = minutes
            }
            for condition in rule.conditions {
                switch condition {
                case .port(let from, let to): ports = from == to ? "\(from)" : "\(from)-\(to)"
                case .process(let contains): process = contains
                case .project(let name): project = name
                case .idleFor(let minutes): idleMinutes = "\(minutes)"
                case .uptimeOver(let minutes): uptimeMinutes = "\(minutes)"
                case .memoryOver(let megabytes): memoryMegabytes = "\(megabytes)"
                case .runtime: runtimes.append(condition)
                }
            }
            for action in rule.then {
                switch action {
                case .notify(let text):
                    notify = true
                    message = text ?? ""
                case .kill(let forced):
                    kill = true
                    force = forced
                case .webhook(let url): webhook = url
                case .exec(let line): command = line
                case .stopRoutes: stopRoutes = true
                }
            }
        }

        private static func trimmed(_ s: String) -> String {
            s.trimmingCharacters(in: .whitespaces)
        }

        private static func number(_ s: String) -> Int?? {
            let t = trimmed(s)
            if t.isEmpty { return .some(nil) }
            guard let n = Int(t), n > 0 else { return nil }
            return .some(n)
        }

        /// "3000" or "3000-3999"; .some(nil) when empty, nil when invalid
        private var portRange: (Int, Int)?? {
            let t = Self.trimmed(ports)
            if t.isEmpty { return .some(nil) }
            let parts = t.split(separator: "-").map { Int($0.trimmingCharacters(in: .whitespaces)) }
            guard (1...2).contains(parts.count), parts.allSatisfy({ $0.map { (1...65535).contains($0) } ?? false }) else { return nil }
            let from = parts[0]!, to = parts.last!!
            return from <= to ? .some((from, to)) : nil
        }

        var problem: String? {
            if Self.trimmed(name).isEmpty { return "Give it a name" }
            if portRange == nil { return "Ports: a number or a range like 3000-3999" }
            if Self.number(idleMinutes) == nil || Self.number(uptimeMinutes) == nil || Self.number(memoryMegabytes) == nil {
                return "Minutes and megabytes are whole numbers"
            }
            let webhook = Self.trimmed(webhook)
            if !webhook.isEmpty, URL(string: webhook)?.scheme?.hasPrefix("http") != true {
                return "The webhook needs an http(s) URL"
            }
            if !notify && !kill && webhook.isEmpty && Self.trimmed(command).isEmpty && !stopRoutes {
                return "Pick at least one thing to do"
            }
            return nil
        }

        var rule: PKDRule? {
            guard problem == nil, let range = portRange else { return nil }
            var conditions: [PKDRule.Condition] = []
            if let (from, to) = range { conditions.append(.port(from: from, to: to)) }
            if !Self.trimmed(process).isEmpty { conditions.append(.process(contains: Self.trimmed(process))) }
            if !Self.trimmed(project).isEmpty { conditions.append(.project(name: Self.trimmed(project))) }
            conditions += runtimes
            if case .some(.some(let n)) = Self.number(idleMinutes) { conditions.append(.idleFor(minutes: n)) }
            if case .some(.some(let n)) = Self.number(uptimeMinutes) { conditions.append(.uptimeOver(minutes: n)) }
            if case .some(.some(let n)) = Self.number(memoryMegabytes) { conditions.append(.memoryOver(megabytes: n)) }

            var actions: [PKDRule.Action] = []
            if notify { actions.append(.notify(message: Self.trimmed(message).isEmpty ? nil : Self.trimmed(message))) }
            if kill { actions.append(.kill(force: force)) }
            if !Self.trimmed(webhook).isEmpty { actions.append(.webhook(url: Self.trimmed(webhook))) }
            if !Self.trimmed(command).isEmpty { actions.append(.exec(command: Self.trimmed(command))) }
            if stopRoutes { actions.append(.stopRoutes) }

            let when: PKDRule.Trigger = switch trigger {
            case .opened: .opened
            case .closed: .closed
            case .clash: .clash
            case .every: .every(minutes: everyMinutes)
            }
            return PKDRule(id: id, name: Self.trimmed(name), enabled: enabled, when: when, conditions: conditions, then: actions)
        }
    }
}
