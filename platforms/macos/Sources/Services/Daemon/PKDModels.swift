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
        let value: Int
    }

    let target: Target
    let mode: String
    let tree: Bool
    let client: String

    static func pid(_ pid: Int, force: Bool) -> PKDKillParams {
        PKDKillParams(
            target: Target(type: "pid", value: pid),
            mode: force ? "force" : "graceful",
            tree: true,
            client: "menu bar"
        )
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
        let host = wildcard ? "*" : (address.contains(":") ? "[\(address)]" : address)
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
}

nonisolated struct PKDRouteStart: Encodable, Sendable {
    let via: String
    let localPort: Int

    enum CodingKeys: String, CodingKey {
        case via
        case localPort = "local_port"
    }

    static func quickTunnel(port: Int) -> PKDRouteStart {
        PKDRouteStart(via: "cloudflare_quick", localPort: port)
    }
}

nonisolated struct PKDRouteID: Encodable, Sendable {
    let id: String
}
