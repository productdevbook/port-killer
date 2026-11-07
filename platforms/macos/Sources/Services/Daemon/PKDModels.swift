/**
 * PKDModels.swift
 * PortKiller
 *
 * The parts of pkd's wire types the app reads (portkiller-proto).
 * Keys arrive in snake_case; PKDClient decodes them as camelCase.
 */

import Foundation

/// One row of `ports.list`: a listener plus the process behind it
nonisolated struct PKDPortRow: Decodable, Sendable, Equatable {
    let port: Int
    let `protocol`: String
    let address: String
    let pid: Int?
    let connections: Int
    let process: PKDProcess?
    let service: String?
    let project: String?
    /// Hosts-file names for the address (kubefwd and the like)
    var hosts: [String]? = nil
}

nonisolated struct PKDProcess: Decodable, Sendable, Equatable {
    let pid: Int
    let name: String
    let command: String
    let cwd: String?
    let user: String?
}

nonisolated struct PKDListPorts: Encodable, Sendable {
    var all = true
}

nonisolated struct PKDKillParams: Encodable, Sendable {
    struct Target: Encodable, Sendable {
        let type: String
        let value: Value

        /// A pid or port is a number; a service or project id a string
        enum Value: Encodable, Sendable {
            case number(Int)
            case text(String)

            func encode(to encoder: Encoder) throws {
                var c = encoder.singleValueContainer()
                switch self {
                case .number(let n): try c.encode(n)
                case .text(let t): try c.encode(t)
                }
            }
        }
    }

    let target: Target
    let mode: String
    let tree: Bool
    let client: String

    static func pid(_ pid: Int, force: Bool) -> PKDKillParams {
        PKDKillParams(
            target: Target(type: "pid", value: .number(pid)),
            mode: force ? "force" : "graceful",
            tree: true,
            client: "menu bar"
        )
    }

    /// A service from `services.list`, or every service of a project
    static func service(_ id: String) -> PKDKillParams {
        PKDKillParams(target: Target(type: "service", value: .text(id)), mode: "graceful", tree: true, client: "menu bar")
    }

    static func project(_ id: String) -> PKDKillParams {
        PKDKillParams(target: Target(type: "project", value: .text(id)), mode: "graceful", tree: true, client: "menu bar")
    }
}

nonisolated struct PKDKillOutcome: Decodable, Sendable {
    struct Failure: Decodable, Sendable {
        let pid: Int?
        let error: String
    }

    let stopped: [Int]
    let failed: [Failure]
}

extension PKDPortRow {
    /// The app's model for this row. `fd` carries the address so a port
    /// bound on both IPv4 and IPv6 still yields distinct rows.
    nonisolated var portInfo: PortInfo {
        let wildcard = address == "0.0.0.0" || address == "::"
        // A hosts-file name says what a kubefwd-style 127.1.x.y doesn't
        let host = hosts?.first ?? (wildcard ? "*" : (address.contains(":") ? "[\(address)]" : address))
        return PortInfo.active(
            port: port,
            pid: pid ?? 0,
            processName: process?.name ?? "unknown",
            address: "\(host):\(port)",
            user: process?.user ?? "-",
            command: process?.command ?? "",
            fd: address,
            workingDirectory: process?.cwd
        )
    }
}

/// A `notify` action from one of pkd's automations, for the app to show
nonisolated struct PKDAlert: Decodable, Sendable, Equatable {
    let title: String
    let body: String
    let port: Int?
}

/// One line of pkd's activity log (`events.list`)
nonisolated struct PKDEvent: Decodable, Sendable, Equatable, Identifiable {
    /// Who caused it: the scanner, a person through a shell, or an automation
    struct Actor: Decodable, Sendable, Equatable {
        let type: String
        let name: String?
    }

    let id: Int
    /// Unix time in milliseconds
    let at: Int64
    let kind: String
    let port: Int?
    let pid: Int?
    let process: String?
    let text: String
    let actor: Actor

    var date: Date {
        Date(timeIntervalSince1970: TimeInterval(at) / 1000)
    }

    /// "via menu bar", "rule Kill 3000", or nothing for what the scanner saw
    var actorLabel: String? {
        switch actor.type {
        case "user": actor.name.map { "via \($0)" }
        case "automation": actor.name.map { "rule \($0)" }
        default: nil
        }
    }
}

nonisolated struct PKDEventsQuery: Encodable, Sendable {
    var limit = 200
}

/// A route pkd supervises (`routes.list`, `route` notifications): a tunnel
/// out to the internet or a forward in from a cluster
nonisolated struct PKDRoute: Decodable, Sendable, Equatable, Identifiable {
    struct Spec: Decodable, Sendable, Equatable {
        /// `cloudflare_quick`, `cloudflare_named`, `tailscale_serve`,
        /// `tailscale_funnel`, `ngrok` or `kubectl`
        let via: String
        let localPort: Int
        let resource: String?
        let namespace: String?
        let remotePort: Int?
        let hostname: String?
        /// A `[[providers]]` entry's name (`via` is `custom`)
        let provider: String?
    }

    let id: String
    let spec: Spec
    let direction: String
    /// `starting`, `live`, `reconnecting`, `stopped` or `failed`
    let state: String
    let reason: String?
    let error: String?
    let address: String?
    let pid: Int?

    var isActive: Bool {
        state == "starting" || state == "live" || state == "reconnecting"
    }

    /// "Cloudflare quick", "kubectl svc/api:80", …
    var provider: String {
        switch spec.via {
        case "cloudflare_quick": "Cloudflare quick"
        case "cloudflare_named": "Cloudflare \(spec.hostname ?? "named")"
        case "tailscale_serve": "Tailscale serve"
        case "tailscale_funnel": "Tailscale funnel"
        case "ngrok": "ngrok"
        case "kubectl": "kubectl \(spec.resource ?? "")\(spec.remotePort.map { ":\($0)" } ?? "")"
        case "custom": spec.provider ?? "custom"
        default: spec.via
        }
    }

    var isInbound: Bool { direction == "inbound" }
}

nonisolated struct PKDRouteStart: Encodable, Sendable {
    let via: String
    let localPort: Int
    /// With `via: custom`: a `[[providers]]` name; pkd fills in the rest
    var provider: String?

    enum CodingKeys: String, CodingKey {
        case via, provider
        case localPort = "local_port"
    }

    /// `custom:<name>` in the Expose picker
    static func picked(_ choice: String, port: Int) -> PKDRouteStart {
        if choice.hasPrefix("custom:") {
            return PKDRouteStart(via: "custom", localPort: port, provider: String(choice.dropFirst("custom:".count)))
        }
        return PKDRouteStart(via: choice, localPort: port)
    }

    static func quickTunnel(port: Int) -> PKDRouteStart {
        PKDRouteStart(via: "cloudflare_quick", localPort: port)
    }

    /// The outbound providers that need nothing but the port
    static let exposeProviders: [(via: String, title: String)] = [
        ("cloudflare_quick", "Cloudflare quick tunnel"),
        ("tailscale_serve", "Tailscale (tailnet only)"),
        ("tailscale_funnel", "Tailscale Funnel (public)"),
        ("ngrok", "ngrok"),
    ]
}

nonisolated struct PKDRouteID: Encodable, Sendable {
    let id: String
}

/// `services.list`: what is running, grouped by the project it belongs to
nonisolated struct PKDInventory: Decodable, Sendable, Equatable {
    let projects: [PKDProject]
    let services: [PKDService]

    static let empty = PKDInventory(projects: [], services: [])

    /// The services of one project, or (project nil) of none
    struct Group: Identifiable, Sendable, Equatable {
        let project: PKDProject?
        let services: [PKDService]

        var id: String { project?.id ?? "" }
    }

    /// Services by project, projects by name; services outside any
    /// project come last
    var grouped: [Group] {
        let byProject = Dictionary(grouping: services, by: \.projectId)
        var groups: [Group] = projects
            .sorted { ($0.name.lowercased(), $0.id) < ($1.name.lowercased(), $1.id) }
            .compactMap { project in
                guard let members = byProject[project.id], !members.isEmpty else { return nil }
                return Group(project: project, services: members.sorted { $0.name < $1.name })
            }
        let known = Set(projects.map(\.id))
        let loose = services.filter { $0.projectId.map { !known.contains($0) } ?? true }
        if !loose.isEmpty {
            groups.append(Group(project: nil, services: loose.sorted { $0.name < $1.name }))
        }
        return groups
    }
}

nonisolated struct PKDProject: Decodable, Sendable, Equatable, Identifiable {
    let id: String
    let name: String
    let root: String?
    let branch: String?
    let kind: String
}

nonisolated struct PKDService: Decodable, Sendable, Equatable, Identifiable {
    struct Source: Decodable, Sendable, Equatable {
        /// `process` or `docker`
        let kind: String
        let image: String?
    }

    let id: String
    let name: String
    let source: Source
    let projectId: String?
    let runtime: String
    let processType: String
    let pid: Int?
    let ports: [Int]
    /// Unix seconds
    let startedAt: Int64
    let rssBytes: Int64
    let cpuPercent: Double
    let connections: Int

    var startedDate: Date? {
        startedAt > 0 ? Date(timeIntervalSince1970: TimeInterval(startedAt)) : nil
    }
}

/// One averaged point of a port's resource history (`history.get`)
nonisolated struct PKDSample: Decodable, Sendable, Equatable, Identifiable {
    /// Unix ms
    let at: Int64
    let port: Int
    let pid: Int?
    let cpuPercent: Double
    let rssBytes: Int64
    let connections: Int
    /// Bytes through the port during this sample or bucket; absent from
    /// older pkd and 0 where the OS gives no per-connection counters
    let bytesIn: Int64?
    let bytesOut: Int64?

    var id: Int64 { at }
    var traffic: Int64 { (bytesIn ?? 0) + (bytesOut ?? 0) }
    var date: Date { Date(timeIntervalSince1970: TimeInterval(at) / 1000) }
}

nonisolated struct PKDHistoryQuery: Encodable, Sendable {
    let port: Int
    /// Unix ms
    let since: Int64
    let bucketMs: Int64

    enum CodingKeys: String, CodingKey {
        case port, since
        case bucketMs = "bucket_ms"
    }

    /// The last `minutes`, one point per minute
    static func last(_ minutes: Int, port: Int) -> PKDHistoryQuery {
        let now = Int64(Date().timeIntervalSince1970 * 1000)
        return PKDHistoryQuery(port: port, since: now - Int64(minutes) * 60_000, bucketMs: 60_000)
    }
}

/// `compare.watch`: sample these ports every second for a while
nonisolated struct PKDCompareWatch: Encodable, Sendable {
    let ports: [Int]
    let durationMs: Int

    enum CodingKeys: String, CodingKey {
        case ports
        case durationMs = "duration_ms"
    }
}

/// What `compare.watch` reports, in full: `pk card` draws it as is
nonisolated struct PKDCompareReport: Codable, Sendable, Equatable {
    struct Stat: Codable, Sendable, Equatable {
        let min: Double
        let avg: Double
        let p95: Double
        let max: Double
    }

    struct Row: Codable, Sendable, Equatable, Identifiable {
        let port: Int
        let service: String?
        let project: String?
        let runtime: String
        let samples: Int
        let cpuPercent: Stat
        let rssBytes: Stat
        let connections: Stat
        let restarts: Int
        let bytesIn: Int64?
        let bytesOut: Int64?

        var traffic: Int64 { (bytesIn ?? 0) + (bytesOut ?? 0) }

        var id: Int { port }
    }

    let since: Int64
    let until: Int64
    let rows: [Row]

    /// As pkd wrote it, for `pk card`
    func json() throws -> Data {
        let encoder = JSONEncoder()
        encoder.keyEncodingStrategy = .convertToSnakeCase
        return try encoder.encode(self)
    }
}

/// The part of `config.get` the app reads: extra tunnel providers
nonisolated struct PKDProvidersConfig: Decodable, Sendable {
    struct Provider: Decodable, Sendable {
        let name: String
    }

    let providers: [Provider]

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        providers = try c.decodeIfPresent([Provider].self, forKey: .providers) ?? []
    }

    enum CodingKeys: String, CodingKey { case providers }
}
