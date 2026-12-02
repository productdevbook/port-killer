import Foundation
import Darwin

/// The helper processes this app started (cloudflared, kubectl, socat), kept
/// on disk so a crashed session's leftovers can be stopped on the next launch
/// without touching the same tools started by anyone else (#131).
///
/// Each entry is a PID with the process name and start time, so a PID that
/// was reused by an unrelated process since is never killed.
final class OwnedProcesses: @unchecked Sendable {
    /// Which part of the app started it, so each cleans up only its own
    enum Kind: String, Codable {
        case tunnel
        case portForward
    }

    struct Entry: Codable, Equatable {
        let kind: Kind
        let pid: Int32
        let name: String
        let startedAt: UInt64
    }

    /// The app's ledger. Outside the app bundle (tests, `swift run`) a
    /// throwaway one, so they can never kill what the installed app started
    static let shared = Bundle.main.bundleIdentifier == "com.portkiller.app"
        ? OwnedProcesses(file: FileManager.default
            .urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("PortKiller/owned-processes.json"))
        : temporary()

    let file: URL
    private let lock = NSLock()

    init(file: URL) {
        self.file = file
    }

    /// A ledger in a fresh temporary directory, for tests
    static func temporary() -> OwnedProcesses {
        OwnedProcesses(file: FileManager.default.temporaryDirectory
            .appendingPathComponent("pk-owned-\(UUID().uuidString).json"))
    }

    /// Remember a process the app just started
    func record(_ process: Process, as kind: Kind) {
        let pid = process.processIdentifier
        guard pid > 0, let info = Self.info(pid: pid) else { return }
        update { $0.append(Entry(kind: kind, pid: pid, name: info.name, startedAt: info.startedAt)) }
    }

    /// Forget a process the app stopped (or saw exit)
    func forget(pid: Int32) {
        update { $0.removeAll { $0.pid == pid } }
    }

    /// SIGKILL the recorded processes of this kind that are still the same
    /// process, and forget them all. Returns the PIDs killed.
    @discardableResult
    func killLeftovers(_ kind: Kind) -> [Int32] {
        var killed: [Int32] = []
        update { entries in
            entries.removeAll { entry in
                guard entry.kind == kind else { return false }
                if let info = Self.info(pid: entry.pid),
                   info.name == entry.name, info.startedAt == entry.startedAt,
                   kill(entry.pid, SIGKILL) == 0 {
                    killed.append(entry.pid)
                }
                return true
            }
        }
        return killed
    }

    var entries: [Entry] {
        lock.withLock { load() }
    }

    // MARK: - Storage

    private func update(_ change: (inout [Entry]) -> Void) {
        lock.withLock {
            var entries = load()
            change(&entries)
            save(entries)
        }
    }

    private func load() -> [Entry] {
        guard let data = try? Data(contentsOf: file) else { return [] }
        return (try? JSONDecoder().decode([Entry].self, from: data)) ?? []
    }

    private func save(_ entries: [Entry]) {
        if entries.isEmpty {
            try? FileManager.default.removeItem(at: file)
            return
        }
        try? FileManager.default.createDirectory(
            at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? JSONEncoder().encode(entries).write(to: file, options: .atomic)
    }

    /// Name and start time (µs since the epoch) of a live process
    static func info(pid: Int32) -> (name: String, startedAt: UInt64)? {
        var bsd = proc_bsdinfo()
        let size = Int32(MemoryLayout<proc_bsdinfo>.size)
        guard proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, &bsd, size) == size else { return nil }
        let name = withUnsafeBytes(of: bsd.pbi_comm) { raw in
            String(decoding: raw.prefix { $0 != 0 }, as: UTF8.self)
        }
        return (name, bsd.pbi_start_tvsec * 1_000_000 + bsd.pbi_start_tvusec)
    }
}
