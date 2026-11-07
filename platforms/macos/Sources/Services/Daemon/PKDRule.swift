/**
 * PKDRule.swift
 * PortKiller
 *
 * pkd's automations (`rules.list` / `rules.set`), mirrored in full so a
 * rule edited here goes back exactly as it came: when something happens,
 * if every condition holds, do every action.
 */

import Foundation

nonisolated struct PKDRule: Codable, Sendable, Equatable, Identifiable {
    var id: String
    var name: String
    var enabled = true
    var when: Trigger
    var conditions: [Condition] = []
    var then: [Action]

    enum CodingKeys: String, CodingKey {
        case id, name, enabled, when, then
        case conditions = "if"
    }

    init(id: String, name: String, enabled: Bool = true, when: Trigger, conditions: [Condition] = [], then: [Action]) {
        self.id = id
        self.name = name
        self.enabled = enabled
        self.when = when
        self.conditions = conditions
        self.then = then
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        name = try c.decode(String.self, forKey: .name)
        enabled = try c.decodeIfPresent(Bool.self, forKey: .enabled) ?? true
        when = try c.decode(Trigger.self, forKey: .when)
        conditions = try c.decodeIfPresent([Condition].self, forKey: .conditions) ?? []
        then = try c.decode([Action].self, forKey: .then)
    }

    /// Made by the app from its favorites, watched ports and auto-kill
    /// rules (`pk migrate --sync`): edit those instead, or the next sync
    /// puts it back
    var isFromAppSettings: Bool { id.hasPrefix("v3-") }

    enum Trigger: Codable, Sendable, Equatable {
        case opened
        case closed
        case clash
        case every(minutes: Int)

        private enum Keys: String, CodingKey { case on, minutes }

        init(from decoder: Decoder) throws {
            let c = try decoder.container(keyedBy: Keys.self)
            switch try c.decode(String.self, forKey: .on) {
            case "opened": self = .opened
            case "closed": self = .closed
            case "clash": self = .clash
            case "every": self = .every(minutes: try c.decode(Int.self, forKey: .minutes))
            case let other:
                throw DecodingError.dataCorruptedError(forKey: .on, in: c, debugDescription: "unknown trigger \(other)")
            }
        }

        func encode(to encoder: Encoder) throws {
            var c = encoder.container(keyedBy: Keys.self)
            switch self {
            case .opened: try c.encode("opened", forKey: .on)
            case .closed: try c.encode("closed", forKey: .on)
            case .clash: try c.encode("clash", forKey: .on)
            case .every(let minutes):
                try c.encode("every", forKey: .on)
                try c.encode(minutes, forKey: .minutes)
            }
        }

        var summary: String {
            switch self {
            case .opened: "When a port opens"
            case .closed: "When a port closes"
            case .clash: "When a port is already taken"
            case .every(let minutes): "Every \(minutes) min"
            }
        }
    }

    enum Condition: Codable, Sendable, Equatable {
        case port(from: Int, to: Int)
        case process(contains: String)
        case project(name: String)
        case runtime(String)
        case uptimeOver(minutes: Int)
        case idleFor(minutes: Int)
        case memoryOver(megabytes: Int)

        private enum Keys: String, CodingKey { case type, from, to, contains, name, runtime, minutes, megabytes }

        init(from decoder: Decoder) throws {
            let c = try decoder.container(keyedBy: Keys.self)
            switch try c.decode(String.self, forKey: .type) {
            case "port": self = .port(from: try c.decode(Int.self, forKey: .from), to: try c.decode(Int.self, forKey: .to))
            case "process": self = .process(contains: try c.decode(String.self, forKey: .contains))
            case "project": self = .project(name: try c.decode(String.self, forKey: .name))
            case "runtime": self = .runtime(try c.decode(String.self, forKey: .runtime))
            case "uptime_over": self = .uptimeOver(minutes: try c.decode(Int.self, forKey: .minutes))
            case "idle_for": self = .idleFor(minutes: try c.decode(Int.self, forKey: .minutes))
            case "memory_over": self = .memoryOver(megabytes: try c.decode(Int.self, forKey: .megabytes))
            case let other:
                throw DecodingError.dataCorruptedError(forKey: .type, in: c, debugDescription: "unknown condition \(other)")
            }
        }

        func encode(to encoder: Encoder) throws {
            var c = encoder.container(keyedBy: Keys.self)
            switch self {
            case .port(let from, let to):
                try c.encode("port", forKey: .type)
                try c.encode(from, forKey: .from)
                try c.encode(to, forKey: .to)
            case .process(let contains):
                try c.encode("process", forKey: .type)
                try c.encode(contains, forKey: .contains)
            case .project(let name):
                try c.encode("project", forKey: .type)
                try c.encode(name, forKey: .name)
            case .runtime(let runtime):
                try c.encode("runtime", forKey: .type)
                try c.encode(runtime, forKey: .runtime)
            case .uptimeOver(let minutes):
                try c.encode("uptime_over", forKey: .type)
                try c.encode(minutes, forKey: .minutes)
            case .idleFor(let minutes):
                try c.encode("idle_for", forKey: .type)
                try c.encode(minutes, forKey: .minutes)
            case .memoryOver(let megabytes):
                try c.encode("memory_over", forKey: .type)
                try c.encode(megabytes, forKey: .megabytes)
            }
        }

        var summary: String {
            switch self {
            case .port(let from, let to): from == to ? "port \(from)" : "ports \(from)–\(to)"
            case .process(let contains): "process has “\(contains)”"
            case .project(let name): "project \(name)"
            case .runtime(let runtime): runtime
            case .uptimeOver(let minutes): "up over \(minutes) min"
            case .idleFor(let minutes): "idle \(minutes) min"
            case .memoryOver(let megabytes): "over \(megabytes) MB"
            }
        }
    }

    enum Action: Codable, Sendable, Equatable {
        case kill(force: Bool)
        case notify(message: String?)
        case webhook(url: String)
        case exec(command: String)
        case stopRoutes

        private enum Keys: String, CodingKey { case `do`, mode, message, url, command }

        init(from decoder: Decoder) throws {
            let c = try decoder.container(keyedBy: Keys.self)
            switch try c.decode(String.self, forKey: .do) {
            case "kill": self = .kill(force: try c.decodeIfPresent(String.self, forKey: .mode) == "force")
            case "notify": self = .notify(message: try c.decodeIfPresent(String.self, forKey: .message))
            case "webhook": self = .webhook(url: try c.decode(String.self, forKey: .url))
            case "exec": self = .exec(command: try c.decode(String.self, forKey: .command))
            case "stop_routes": self = .stopRoutes
            case let other:
                throw DecodingError.dataCorruptedError(forKey: .do, in: c, debugDescription: "unknown action \(other)")
            }
        }

        func encode(to encoder: Encoder) throws {
            var c = encoder.container(keyedBy: Keys.self)
            switch self {
            case .kill(let force):
                try c.encode("kill", forKey: .do)
                try c.encode(force ? "force" : "graceful", forKey: .mode)
            case .notify(let message):
                try c.encode("notify", forKey: .do)
                try c.encodeIfPresent(message, forKey: .message)
            case .webhook(let url):
                try c.encode("webhook", forKey: .do)
                try c.encode(url, forKey: .url)
            case .exec(let command):
                try c.encode("exec", forKey: .do)
                try c.encode(command, forKey: .command)
            case .stopRoutes:
                try c.encode("stop_routes", forKey: .do)
            }
        }

        var summary: String {
            switch self {
            case .kill(let force): force ? "force kill" : "kill"
            case .notify: "notify"
            case .webhook(let url): "POST \(URL(string: url)?.host() ?? url)"
            case .exec(let command): "run `\(command)`"
            case .stopRoutes: "stop routes"
            }
        }
    }

    /// "When a port opens · port 3000 → notify, kill"
    var summary: String {
        let conditions = conditions.map(\.summary)
        let head = ([when.summary] + conditions).joined(separator: " · ")
        return "\(head) → \(then.map(\.summary).joined(separator: ", "))"
    }
}
