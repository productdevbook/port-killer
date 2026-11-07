import Foundation
import Testing
@testable import PortKiller

/// Wire types against what pkd really sends, and (when `PKD_TEST_SOCKET`
/// points at a running pkd) a live round trip.
struct PKDClientTests {

    static let row = #"""
    {"address": "127.0.0.1", "connections": 0, "pid": 53297, "port": 47621, "process": {"command": "Python -m http.server 47621 --bind 127.0.0.1", "cpu_percent": 0.0088, "cwd": "/Users/code/opensource/port-killer", "exe": "/usr/bin/python3", "name": "Python", "pid": 53297, "ppid": 1, "process_type": "development", "rss_bytes": 17694720, "runtime": "python", "started_at": 1794038083, "user": "code"}, "project": "portkiller", "protocol": "tcp", "service": "http.server 127.0.0.1", "service_id": "pid:53297"}
    """#

    static func decode(_ json: String) throws -> PKDPortRow {
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        return try decoder.decode(PKDPortRow.self, from: Data(json.utf8))
    }

    @Test("Decodes history samples with and without traffic")
    func decodesSamples() throws {
        let json = #"""
        [{"at": 1000, "port": 3000, "pid": 42, "cpu_percent": 1.5, "rss_bytes": 2048, "connections": 3, "bytes_in": 900, "bytes_out": 24000},
         {"at": 2000, "port": 3000, "pid": null, "cpu_percent": 0, "rss_bytes": 0, "connections": 0}]
        """#
        let samples = try PKDClient.decoder.decode([PKDSample].self, from: Data(json.utf8))
        #expect(samples[0].traffic == 24_900)
        // An older pkd sends no byte counts
        #expect(samples[1].traffic == 0)
    }

    @Test("Decodes a ports.list row")
    func decodesRow() throws {
        let row = try Self.decode(Self.row)
        #expect(row.port == 47621)
        #expect(row.pid == 53297)
        #expect(row.process?.name == "Python")
        #expect(row.project == "portkiller")
    }

    @Test("Maps a row onto PortInfo")
    func mapsToPortInfo() throws {
        let info = try Self.decode(Self.row).portInfo
        #expect(info.port == 47621)
        #expect(info.address == "127.0.0.1:47621")
        #expect(info.user == "code")
        #expect(info.workingDirectory == "/Users/code/opensource/port-killer")
        #expect(info.isActive)
    }

    @Test("A hosts-file name stands in for the address")
    func hostsName() throws {
        let json = Self.row.replacingOccurrences(of: #""address": "127.0.0.1""#,
            with: #""address": "127.1.29.1", "hosts": ["pushgateway.monitoring", "pushgateway-monitoring"]"#)
        let info = try Self.decode(json).portInfo
        #expect(info.address == "pushgateway.monitoring:47621")
    }

    @Test("Wildcard and IPv6 addresses read like lsof's")
    func addresses() throws {
        let any = try Self.decode(Self.row.replacingOccurrences(of: "\"127.0.0.1\"", with: "\"0.0.0.0\"")).portInfo
        #expect(any.address == "*:47621")
        let v6 = try Self.decode(Self.row.replacingOccurrences(of: "\"127.0.0.1\"", with: "\"::1\"")).portInfo
        #expect(v6.address == "[::1]:47621")
        #expect(any.id != v6.id)
    }

    @Test("Decodes activity events and who caused them")
    func decodesEvents() throws {
        let json = #"""
        [{"id": 7, "at": 1794038083123, "kind": "killed", "port": 3000, "pid": 412, "process": "node", "project_id": null, "text": "stopped node (412)", "actor": {"type": "user", "name": "menu bar"}},
         {"id": 6, "at": 1794038080000, "kind": "opened", "port": 3000, "pid": null, "process": null, "project_id": null, "text": "node opened 3000", "actor": {"type": "system"}},
         {"id": 5, "at": 1794038070000, "kind": "rule", "port": null, "pid": null, "process": null, "project_id": null, "text": "notified", "actor": {"type": "automation", "name": "Watch 3000"}}]
        """#
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        let events = try decoder.decode([PKDEvent].self, from: Data(json.utf8))
        #expect(events.map(\.actorLabel) == ["via menu bar", nil, "rule Watch 3000"])
        #expect(events[0].date.timeIntervalSince1970 == 1794038083.123)
        #expect(ActivityView.Kind.kills.includes(events[0]))
        #expect(ActivityView.Kind.ports.includes(events[1]))
        #expect(ActivityView.Kind.automations.includes(events[2]))
        #expect(!ActivityView.Kind.kills.includes(events[1]))
    }

    @Test("Socket path follows pkd's rules")
    func socketPath() {
        #expect(PKDClient.defaultSocketPath(environment: ["PORTKILLER_SOCKET": "/tmp/x.sock"]) == "/tmp/x.sock")
        #expect(PKDClient.defaultSocketPath(environment: ["HOME": "/Users/a"])
            == "/Users/a/Library/Application Support/PortKiller/pkd.sock")
        let long = "/Users/" + String(repeating: "a", count: 80)
        #expect(PKDClient.defaultSocketPath(environment: ["HOME": long, "USER": "a"]) == "/tmp/portkiller-a/pkd.sock")
    }

    @Test("No daemon reads as notRunning")
    func notRunning() {
        let client = PKDClient(socketPath: "/tmp/pk-nothing-\(getpid()).sock")
        #expect(!client.isRunning())
        #expect(throws: PKDError.notRunning) {
            let _: [PKDPortRow] = try client.call("ports.list", PKDListPorts())
        }
    }

    @Test("Round trip with a running pkd", .enabled(if: ProcessInfo.processInfo.environment["PKD_TEST_SOCKET"] != nil))
    func live() async throws {
        let client = PKDClient(socketPath: ProcessInfo.processInfo.environment["PKD_TEST_SOCKET"]!)
        let rows: [PKDPortRow] = try client.call("ports.list", PKDListPorts())
        #expect(!rows.isEmpty)
        #expect(throws: PKDError.self) {
            let _: Bool = try client.call("no.such.method", [String: String]())
        }
        let scanner = DaemonPortScanner(client: client)
        let ports = await scanner.scanPorts()
        #expect(await scanner.usingDaemon)
        #expect(ports.count == Set(ports.map(\.id)).count)
    }

    @Test("Kills through pkd", .enabled(if: ProcessInfo.processInfo.environment["PKD_TEST_SOCKET"] != nil))
    func kill() async throws {
        let client = PKDClient(socketPath: ProcessInfo.processInfo.environment["PKD_TEST_SOCKET"]!)
        let server = Process()
        server.executableURL = URL(fileURLWithPath: "/usr/bin/python3")
        server.arguments = ["-m", "http.server", "47629", "--bind", "127.0.0.1"]
        server.standardOutput = FileHandle.nullDevice
        server.standardError = FileHandle.nullDevice
        try server.run()
        defer { if server.isRunning { server.terminate() } }

        struct None: Encodable {}
        let scanner = DaemonPortScanner(client: client)
        var found: PortInfo?
        for _ in 0..<20 where found == nil {
            try await Task.sleep(for: .milliseconds(500))
            let _: AnyDecodable = try client.call("scan.now", None())
            found = await scanner.scanPorts().first { $0.port == 47629 }
        }
        let port = try #require(found)
        #expect(await scanner.killProcessGracefully(pid: port.pid))
        try await Task.sleep(for: .milliseconds(500))
        #expect(!server.isRunning)

        // The kill is in the activity log, credited to the app
        let events: [PKDEvent] = try client.call("events.list", PKDEventsQuery(limit: 20))
        #expect(events.contains { $0.kind == "killed" && $0.pid == port.pid && $0.actorLabel == "via menu bar" })
    }

    @Test("Subscription hears pkd's events", .enabled(if: ProcessInfo.processInfo.environment["PKD_TEST_SOCKET"] != nil))
    func subscription() async throws {
        let socket = ProcessInfo.processInfo.environment["PKD_TEST_SOCKET"]!
        let heard = Heard()
        let sub = PKDSubscription(topics: ["events"], socketPath: socket) { method, _ in heard.add(method) }
        defer { sub.stop() }
        for _ in 0..<20 where !sub.isConnected {
            try await Task.sleep(for: .milliseconds(100))
        }
        #expect(sub.isConnected)

        let server = Process()
        server.executableURL = URL(fileURLWithPath: "/usr/bin/python3")
        server.arguments = ["-m", "http.server", "47628", "--bind", "127.0.0.1"]
        server.standardOutput = FileHandle.nullDevice
        server.standardError = FileHandle.nullDevice
        try server.run()
        defer { if server.isRunning { server.terminate() } }

        struct None: Encodable {}
        let client = PKDClient(socketPath: socket)
        for _ in 0..<20 where !heard.methods.contains("event") {
            try await Task.sleep(for: .milliseconds(500))
            let _: AnyDecodable = try client.call("scan.now", None())
        }
        #expect(heard.methods.first == "subscribed")
        #expect(heard.methods.contains("event"))
    }
}

extension PKDClientTests {
    @Test("Automation alerts reach the app", .enabled(if: ProcessInfo.processInfo.environment["PKD_TEST_SOCKET"] != nil))
    func alerts() async throws {
        let socket = ProcessInfo.processInfo.environment["PKD_TEST_SOCKET"]!
        let client = PKDClient(socketPath: socket)
        let rule: [[String: Any]] = [[
            "id": "swift-test", "name": "Swift test", "when": ["on": "opened"],
            "if": [["type": "port", "from": 47627, "to": 47627]],
            "then": [["do": "notify", "message": "47627 is up"]],
        ]]
        let _: AnyDecodable = try client.call("rules.set", RawJSON(rule))
        defer { let _: AnyDecodable? = try? client.call("rules.set", RawJSON([[String: Any]]())) }

        let alerts = Alerts()
        let sub = PKDSubscription(topics: ["alerts"], socketPath: socket) { method, params in
            if method == "alert", let params, let a = try? JSONDecoder().decode(PKDAlert.self, from: params) {
                alerts.add(a)
            }
        }
        defer { sub.stop() }
        for _ in 0..<20 where !sub.isConnected {
            try await Task.sleep(for: .milliseconds(100))
        }

        let server = Process()
        server.executableURL = URL(fileURLWithPath: "/usr/bin/python3")
        server.arguments = ["-m", "http.server", "47627", "--bind", "127.0.0.1"]
        server.standardOutput = FileHandle.nullDevice
        server.standardError = FileHandle.nullDevice
        try server.run()
        defer { if server.isRunning { server.terminate() } }

        struct None: Encodable {}
        for _ in 0..<20 where alerts.list.isEmpty {
            try await Task.sleep(for: .milliseconds(500))
            let _: AnyDecodable = try client.call("scan.now", None())
        }
        #expect(alerts.list.first == PKDAlert(title: "Swift test", body: "47627 is up", port: 47627))
    }
}

/// Any JSON value as request params
private struct RawJSON: Encodable {
    let value: Any
    init(_ value: Any) { self.value = value }
    func encode(to encoder: Encoder) throws {
        let data = try JSONSerialization.data(withJSONObject: value)
        let decoded = try JSONDecoder().decode(JSONValue.self, from: data)
        try decoded.encode(to: encoder)
    }
}

private enum JSONValue: Codable {
    case object([String: JSONValue]), array([JSONValue]), string(String), number(Double), bool(Bool), null
    init(from decoder: Decoder) throws {
        let c = try decoder.singleValueContainer()
        if c.decodeNil() { self = .null }
        else if let b = try? c.decode(Bool.self) { self = .bool(b) }
        else if let n = try? c.decode(Double.self) { self = .number(n) }
        else if let s = try? c.decode(String.self) { self = .string(s) }
        else if let a = try? c.decode([JSONValue].self) { self = .array(a) }
        else { self = .object(try c.decode([String: JSONValue].self)) }
    }
    func encode(to encoder: Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .object(let o): try c.encode(o)
        case .array(let a): try c.encode(a)
        case .string(let s): try c.encode(s)
        case .number(let n): if n == n.rounded() { try c.encode(Int(n)) } else { try c.encode(n) }
        case .bool(let b): try c.encode(b)
        case .null: try c.encodeNil()
        }
    }
}

private final class Alerts: @unchecked Sendable {
    private let lock = NSLock()
    private var items: [PKDAlert] = []
    var list: [PKDAlert] { lock.withLock { items } }
    func add(_ a: PKDAlert) { lock.withLock { items.append(a) } }
}

private final class Heard: @unchecked Sendable {
    private let lock = NSLock()
    private var list: [String] = []
    var methods: [String] { lock.withLock { list } }
    func add(_ m: String) { lock.withLock { list.append(m) } }
}

/// Accepts any JSON result we don't care to read
struct AnyDecodable: Decodable {
    init(from decoder: Decoder) throws {}
}

/// Quick tunnels through pkd: they survive the app, and the app follows
/// their state. The live test needs `PKD_TEST_TUNNELS=1` besides
/// `PKD_TEST_SOCKET`, and a pkd whose PATH has a `cloudflared` (a stub
/// printing a trycloudflare URL will do).
@MainActor
struct DaemonTunnelTests {
    @Test("Decodes a route", arguments: [
        #"{"id": "route-3", "spec": {"via": "cloudflare_quick", "local_port": 3000, "expires_in_ms": null}, "direction": "outbound", "state": "live", "address": "https://a-b.trycloudflare.com", "started_at": 1, "expires_at": null, "pid": 9}"#,
        #"{"id": "route-4", "spec": {"via": "kubectl", "local_port": 8080, "namespace": "default", "resource": "svc/api", "remote_port": 80}, "direction": "inbound", "state": "failed", "error": "no context", "address": null, "started_at": 1, "expires_at": null, "pid": null}"#,
    ])
    func decodesRoute(json: String) throws {
        let route = try PKDClient.decoder.decode(PKDRoute.self, from: Data(json.utf8))
        if route.spec.via == "kubectl" {
            #expect(route.spec.remotePort == 80)
            #expect(route.error == "no context")
            #expect(!route.isActive)
        } else {
            #expect(route.spec.localPort == 3000)
            #expect(route.isActive)
        }
    }

    @Test("Routes name their provider")
    func providers() throws {
        let kubectl = #"{"id": "route-4", "spec": {"via": "kubectl", "local_port": 8080, "namespace": "default", "resource": "svc/api", "remote_port": 80}, "direction": "inbound", "state": "live", "address": "localhost:8080", "started_at": 1, "pid": 3}"#
        let route = try PKDClient.decoder.decode(PKDRoute.self, from: Data(kubectl.utf8))
        #expect(route.provider == "kubectl svc/api:80")
        #expect(route.isInbound)
        let json = String(decoding: try JSONEncoder().encode(PKDRouteStart(via: "tailscale_serve", localPort: 3000)), as: UTF8.self)
        #expect(json.contains(#""local_port":3000"#))
        #expect(!json.contains("provider"))

        let custom = PKDRouteStart.picked("custom:bore", port: 4000)
        #expect(custom.via == "custom" && custom.provider == "bore")
        let plugin = #"{"id": "route-5", "spec": {"via": "custom", "provider": "bore", "command": ["bore"], "live": "bore.pub:", "local_port": 4000}, "direction": "outbound", "state": "live", "address": "bore.pub:41234", "started_at": 1, "pid": 6}"#
        #expect(try PKDClient.decoder.decode(PKDRoute.self, from: Data(plugin.utf8)).provider == "bore")
    }

    @Test("A missing provider is an error, not a crash", .enabled(if: ProcessInfo.processInfo.environment["PKD_TEST_SOCKET"] != nil))
    func missingProvider() throws {
        let client = PKDClient(socketPath: ProcessInfo.processInfo.environment["PKD_TEST_SOCKET"]!)
        do {
            let _: PKDRoute = try client.call("routes.start", PKDRouteStart(via: "ngrok", localPort: 4199))
            Issue.record("ngrok is not installed here; expected an error")
        } catch let error as PKDError {
            #expect(error.message.contains("ngrok"))
        }
    }

    @Test("A route from elsewhere shows up, and failing keeps its error")
    func followsRoutes() throws {
        let manager = TunnelManager(daemon: nil)
        let live = #"{"id": "route-1", "spec": {"via": "cloudflare_quick", "local_port": 4100}, "direction": "outbound", "state": "live", "address": "https://x-y.trycloudflare.com", "started_at": 1, "pid": 5}"#
        manager.apply(try PKDClient.decoder.decode(PKDRoute.self, from: Data(live.utf8)))
        let tunnel = try #require(manager.tunnelState(for: 4100))
        #expect(tunnel.status == .active)
        #expect(tunnel.tunnelURL == "https://x-y.trycloudflare.com")

        let failed = live.replacingOccurrences(of: #""state": "live""#, with: #""state": "failed", "error": "gone""#)
        manager.apply(try PKDClient.decoder.decode(PKDRoute.self, from: Data(failed.utf8)))
        #expect(tunnel.status == .error)
        #expect(tunnel.lastError == "gone")
        #expect(tunnel.routeID == nil)
    }

    @Test("Starts and stops a quick tunnel through pkd", .enabled(if: ProcessInfo.processInfo.environment["PKD_TEST_TUNNELS"] != nil))
    func live() async throws {
        let client = PKDClient(socketPath: ProcessInfo.processInfo.environment["PKD_TEST_SOCKET"]!)
        let manager = TunnelManager(daemon: client)
        manager.startTunnel(for: 4101)

        // pkd holds a quick tunnel at `starting` until its URL resolves,
        // which a stub's never does: wait for the URL to be printed
        var printed = false
        for _ in 0..<40 where !printed {
            try await Task.sleep(for: .milliseconds(250))
            await manager.syncRoutes()
            let routes: [PKDRoute] = try client.call("routes.list", [String: String]())
            printed = routes.contains { $0.spec.localPort == 4101 && $0.isActive && $0.address != nil }
        }
        #expect(printed)
        let started = try #require(manager.tunnelState(for: 4101))
        #expect(started.routeID != nil, "\(started.lastError ?? "")")
        #expect(started.status == .starting)
        #expect(manager.tunnels.filter { $0.port == 4101 }.count == 1)

        // Quitting the app leaves pkd's tunnel running
        await manager.stopLocalTunnels()
        #expect(manager.tunnelState(for: 4101) != nil)

        // routes.stop answers with the route, as the Routes page reads it
        let id = try #require(started.routeID)
        let stopped: PKDRoute = try client.call("routes.stop", PKDRouteID(id: id))
        #expect(!stopped.isActive)
        manager.stopTunnel(for: 4101)
        try await Task.sleep(for: .milliseconds(500))
        let routes: [PKDRoute] = try client.call("routes.list", [String: String]())
        #expect(!routes.contains { $0.spec.localPort == 4101 && $0.isActive })
        #expect(manager.tunnelState(for: 4101) == nil)
    }
}

/// The Services page: pkd's inventory, grouped by project, stopped whole
struct DaemonServicesTests {
    static let inventory = #"""
    {"taken_at": 1, "projects": [
      {"id": "/src/web", "name": "web", "root": "/src/web", "branch": "main", "kind": "git"},
      {"id": "/src/empty", "name": "empty", "root": "/src/empty", "branch": null, "kind": "node"},
      {"id": "/src/api", "name": "Api", "root": "/src/api", "branch": null, "kind": "cargo"}],
     "services": [
      {"id": "pid:2", "name": "vite", "source": {"kind": "process"}, "project_id": "/src/web", "runtime": "node", "process_type": "development", "pid": 2, "ports": [5173, 24678], "started_at": 1794000362, "rss_bytes": 54001664, "cpu_percent": 0.5, "connections": 1},
      {"id": "pid:1", "name": "api", "source": {"kind": "process"}, "project_id": "/src/api", "runtime": "rust", "process_type": "development", "pid": 1, "ports": [8080], "started_at": 0, "rss_bytes": 0, "cpu_percent": 0, "connections": 0},
      {"id": "container:ab", "name": "db-1", "source": {"kind": "docker", "container_id": "ab", "image": "postgres:16"}, "project_id": null, "runtime": "unknown", "process_type": "database", "pid": null, "ports": [5432], "started_at": 0, "rss_bytes": 0, "cpu_percent": 0, "connections": 0}]}
    """#

    @Test("Groups services by project, loose ones last")
    func groups() throws {
        let inventory = try PKDClient.decoder.decode(PKDInventory.self, from: Data(Self.inventory.utf8))
        let groups = inventory.grouped
        #expect(groups.map { $0.project?.name } == ["Api", "web", nil])
        #expect(groups[1].services.first?.ports == [5173, 24678])
        #expect(groups[2].services.first?.source.image == "postgres:16")
        #expect(groups[0].services.first?.startedDate == nil)
    }

    @Test("Service and project targets encode as pkd reads them")
    func targets() throws {
        let encoder = JSONEncoder()
        encoder.outputFormatting = .sortedKeys
        let json = String(decoding: try encoder.encode(PKDKillParams.service("pid:2")), as: UTF8.self)
        #expect(json.contains(#""target":{"type":"service","value":"pid:2"}"#))
        let pid = String(decoding: try JSONEncoder().encode(PKDKillParams.pid(7, force: true)), as: UTF8.self)
        #expect(pid.contains(#""value":7"#))
    }

    @Test("Stops a service through pkd", .enabled(if: ProcessInfo.processInfo.environment["PKD_TEST_SOCKET"] != nil))
    func stopsService() async throws {
        let client = PKDClient(socketPath: ProcessInfo.processInfo.environment["PKD_TEST_SOCKET"]!)
        let server = Process()
        server.executableURL = URL(fileURLWithPath: "/usr/bin/python3")
        server.arguments = ["-m", "http.server", "47631", "--bind", "127.0.0.1"]
        server.standardOutput = FileHandle.nullDevice
        server.standardError = FileHandle.nullDevice
        try server.run()
        defer { if server.isRunning { server.terminate() } }

        struct None: Encodable {}
        var found: PKDService?
        for _ in 0..<20 where found == nil {
            try await Task.sleep(for: .milliseconds(500))
            let _: AnyDecodable = try client.call("scan.now", None())
            let inventory: PKDInventory = try client.call("services.list", None())
            found = inventory.services.first { $0.ports.contains(47631) }
        }
        let service = try #require(found)
        var killer = client
        killer.timeout = 15
        let outcome: PKDKillOutcome = try killer.call("kill", PKDKillParams.service(service.id))
        #expect(outcome.failed.isEmpty)
        try await Task.sleep(for: .milliseconds(500))
        #expect(!server.isRunning)
    }
}
