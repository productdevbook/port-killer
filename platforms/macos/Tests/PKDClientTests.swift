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

    @Test("Wildcard and IPv6 addresses read like lsof's")
    func addresses() throws {
        let any = try Self.decode(Self.row.replacingOccurrences(of: "\"127.0.0.1\"", with: "\"0.0.0.0\"")).portInfo
        #expect(any.address == "*:47621")
        let v6 = try Self.decode(Self.row.replacingOccurrences(of: "\"127.0.0.1\"", with: "\"::1\"")).portInfo
        #expect(v6.address == "[::1]:47621")
        #expect(any.id != v6.id)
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
    }

    @Test("Subscription hears pkd's events", .enabled(if: ProcessInfo.processInfo.environment["PKD_TEST_SOCKET"] != nil))
    func subscription() async throws {
        let socket = ProcessInfo.processInfo.environment["PKD_TEST_SOCKET"]!
        let heard = Heard()
        let sub = PKDSubscription(topics: ["events"], socketPath: socket) { heard.add($0) }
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

private final class Heard: @unchecked Sendable {
    private let lock = NSLock()
    private var list: [String] = []
    var methods: [String] { lock.withLock { list } }
    func add(_ m: String) { lock.withLock { list.append(m) } }
}

/// Accepts any JSON result we don't care to read
private struct AnyDecodable: Decodable {
    init(from decoder: Decoder) throws {}
}
