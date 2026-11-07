/**
 * PKDSubscription.swift
 * PortKiller
 *
 * A long-lived connection to pkd that calls back on every pushed
 * notification of the chosen topics, reconnecting while pkd is away.
 */

import Foundation
import Darwin

nonisolated final class PKDSubscription: @unchecked Sendable {
    private let client: PKDClient
    private let topics: [String]
    private let onNotification: @Sendable (String, Data?) -> Void
    private let lock = NSLock()
    private var fd: Int32 = -1
    private var stopped = false
    private var connected = false

    /// Whether the subscription is attached to a running pkd right now
    var isConnected: Bool {
        lock.withLock { connected }
    }

    /// - Parameter onNotification: called on a background thread with the
    ///   notification's method (`event`, `alert`, …) and, for `alert` and
    ///   `route`, its params as JSON;
    ///   `subscribed` (no params) after every (re)connect
    init(
        topics: [String],
        socketPath: String = PKDClient.defaultSocketPath(),
        onNotification: @escaping @Sendable (String, Data?) -> Void
    ) {
        // No read timeout: the connection idles until pkd pushes something
        self.client = PKDClient(socketPath: socketPath, timeout: 0)
        self.topics = topics
        self.onNotification = onNotification
        let thread = Thread { [weak self] in self?.run() }
        thread.name = "pkd subscription"
        thread.qualityOfService = .utility
        thread.start()
    }

    func stop() {
        lock.withLock {
            stopped = true
            if fd >= 0 { shutdown(fd, SHUT_RDWR) }
        }
    }

    deinit {
        stop()
    }

    private struct Subscribe: Encodable {
        let jsonrpc = "2.0"
        let id = 1
        let method = "subscribe"
        let params: Params
        struct Params: Encodable { let topics: [String] }
    }

    private struct Incoming: Decodable {
        let method: String?
    }

    /// Notifications whose params the app reads (an inventory is large and
    /// arrives every scan, so it isn't passed on)
    private static let withParams: Set<String> = ["alert", "route"]

    /// The raw `params` of a notification line
    private static func params(of line: Data) -> Data? {
        guard let object = try? JSONSerialization.jsonObject(with: line) as? [String: Any],
              let params = object["params"] else { return nil }
        return try? JSONSerialization.data(withJSONObject: params, options: [.fragmentsAllowed])
    }

    private func run() {
        var delay: TimeInterval = 1
        while !lock.withLock({ stopped }) {
            if session() {
                delay = 1
            }
            lock.withLock { connected = false }
            Thread.sleep(forTimeInterval: delay)
            delay = min(delay * 2, 10)
        }
    }

    /// One connection; true when it got as far as subscribing
    private func session() -> Bool {
        guard let socket = try? client.connect() else { return false }
        let go = lock.withLock { () -> Bool in
            if stopped { return false }
            fd = socket
            return true
        }
        defer {
            lock.withLock { fd = -1 }
            close(socket)
        }
        guard go else { return false }

        do {
            var line = try JSONEncoder().encode(Subscribe(params: .init(topics: topics)))
            line.append(UInt8(ascii: "\n"))
            try client.writeAll(socket, line)
            lock.withLock { connected = true }
            // Catch up on whatever changed while we were away
            onNotification("subscribed", nil)
            var buffer = Data()
            while true {
                let raw = try client.readLine(socket, buffer: &buffer)
                if let method = (try? JSONDecoder().decode(Incoming.self, from: raw))?.method {
                    onNotification(method, Self.withParams.contains(method) ? Self.params(of: raw) : nil)
                }
            }
        } catch {
            return lock.withLock { connected }
        }
    }
}
