/**
 * PKDClient.swift
 * PortKiller
 *
 * Talks to pkd, the PortKiller daemon, over its Unix socket:
 * newline-delimited JSON-RPC 2.0, one short connection per call.
 */

import Foundation
import Darwin

enum PKDError: Error, Equatable {
    /// No daemon to talk to; nothing was sent
    case notRunning
    /// The request went out but no answer came back: pkd may be acting on it
    case io(String)
    case rpc(code: Int, message: String)
    case decode(String)

    /// What to show a person
    var message: String {
        switch self {
        case .notRunning: "PortKiller's daemon is not running"
        case .io(let detail), .decode(let detail): detail
        case .rpc(_, let message): message
        }
    }
}

/// One request/response round trip to pkd
nonisolated struct PKDClient: Sendable {
    let socketPath: String
    var timeout: TimeInterval = 3

    /// The socket pkd listens on for this user: `$PORTKILLER_SOCKET`, else
    /// `~/Library/Application Support/PortKiller/pkd.sock`, else (when that
    /// path is too long for a socket) `/tmp/portkiller-$USER/pkd.sock`
    static func defaultSocketPath(environment: [String: String] = ProcessInfo.processInfo.environment) -> String {
        if let over = environment["PORTKILLER_SOCKET"], !over.isEmpty {
            return over
        }
        let home = environment["HOME"] ?? NSHomeDirectory()
        let path = home + "/Library/Application Support/PortKiller/pkd.sock"
        if path.utf8.count > 100 {
            return "/tmp/portkiller-\(environment["USER"] ?? "default")/pkd.sock"
        }
        return path
    }

    /// Reads pkd's snake_case keys
    static var decoder: JSONDecoder {
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        return decoder
    }

    init(socketPath: String = PKDClient.defaultSocketPath(), timeout: TimeInterval = 3) {
        self.socketPath = socketPath
        self.timeout = timeout
    }

    /// Call `method` and decode its result
    func call<P: Encodable, R: Decodable>(_ method: String, _ params: P, as: R.Type = R.self) throws -> R {
        let fd = try connect()
        defer { close(fd) }

        var request = try JSONEncoder().encode(Request(id: 1, method: method, params: params))
        request.append(UInt8(ascii: "\n"))
        try writeAll(fd, request)

        // Skip anything that isn't our response (pkd may push notifications)
        var buffer = Data()
        while true {
            let line = try readLine(fd, buffer: &buffer)
            guard !line.isEmpty else { continue }
            let decoder = Self.decoder
            let envelope: Envelope<R>
            do {
                envelope = try decoder.decode(Envelope<R>.self, from: line)
            } catch {
                throw PKDError.decode(String(describing: error))
            }
            guard envelope.id == 1 else { continue }
            if let error = envelope.error {
                throw PKDError.rpc(code: error.code, message: error.message)
            }
            guard let result = envelope.result else {
                throw PKDError.decode("response without result")
            }
            return result
        }
    }

    /// Whether a daemon answers on the socket right now
    func isRunning() -> Bool {
        guard let fd = try? connect() else { return false }
        close(fd)
        return true
    }

    // MARK: - Wire

    private struct Request<P: Encodable>: Encodable {
        let jsonrpc = "2.0"
        let id: Int
        let method: String
        let params: P
    }

    private struct Envelope<R: Decodable>: Decodable {
        let id: Int?
        let result: R?
        let error: RPCError?
    }

    private struct RPCError: Decodable {
        let code: Int
        let message: String
    }

    // MARK: - Socket

    func connect() throws -> Int32 {
        let fd = socket(AF_UNIX, SOCK_STREAM, 0)
        guard fd >= 0 else { throw PKDError.notRunning }

        var noSigPipe: Int32 = 1
        setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &noSigPipe, socklen_t(MemoryLayout<Int32>.size))
        var tv = timeval(tv_sec: Int(timeout), tv_usec: Int32((timeout - floor(timeout)) * 1_000_000))
        setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, socklen_t(MemoryLayout<timeval>.size))
        setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &tv, socklen_t(MemoryLayout<timeval>.size))

        var addr = sockaddr_un()
        addr.sun_family = sa_family_t(AF_UNIX)
        let path = Array(socketPath.utf8)
        let capacity = MemoryLayout.size(ofValue: addr.sun_path)
        guard path.count < capacity else {
            close(fd)
            throw PKDError.notRunning
        }
        withUnsafeMutableBytes(of: &addr.sun_path) { raw in
            raw.copyBytes(from: path)
            raw[path.count] = 0
        }
        let len = socklen_t(MemoryLayout<sockaddr_un>.size)
        let rc = withUnsafePointer(to: &addr) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { Darwin.connect(fd, $0, len) }
        }
        guard rc == 0 else {
            close(fd)
            throw PKDError.notRunning
        }
        return fd
    }

    func writeAll(_ fd: Int32, _ data: Data) throws {
        try data.withUnsafeBytes { raw in
            var sent = 0
            while sent < raw.count {
                let n = Darwin.write(fd, raw.baseAddress! + sent, raw.count - sent)
                if n < 0 {
                    if errno == EINTR { continue }
                    throw PKDError.io("write: \(String(cString: strerror(errno)))")
                }
                sent += n
            }
        }
    }

    func readLine(_ fd: Int32, buffer: inout Data) throws -> Data {
        var chunk = [UInt8](repeating: 0, count: 64 * 1024)
        while true {
            if let nl = buffer.firstIndex(of: UInt8(ascii: "\n")) {
                let line = buffer[buffer.startIndex..<nl]
                buffer.removeSubrange(buffer.startIndex...nl)
                return Data(line)
            }
            let n = Darwin.read(fd, &chunk, chunk.count)
            if n < 0 {
                if errno == EINTR { continue }
                throw PKDError.io(errno == EAGAIN ? "timed out" : "read: \(String(cString: strerror(errno)))")
            }
            if n == 0 {
                throw PKDError.io("pkd closed the connection")
            }
            buffer.append(contentsOf: chunk[0..<n])
        }
    }
}
