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
