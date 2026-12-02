import Foundation
import Testing
@testable import PortKiller

/**
 * #131: cleanup used `pkill -f` on a command-line pattern and killed every
 * matching cloudflared / kubectl on the machine. It now kills only the
 * processes this app recorded when it started them.
 */
struct OwnedProcessesTests {

    private func sleeper() throws -> Process {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/bin/sleep")
        process.arguments = ["30"]
        try process.run()
        return process
    }

    @Test("Kills only what it recorded, of the asked kind")
    func killsOnlyRecorded() throws {
        let owned = OwnedProcesses.temporary()
        let ours = try sleeper()
        let theirs = try sleeper()
        let otherKind = try sleeper()
        defer { [theirs, otherKind].forEach { $0.terminate() } }
        owned.record(ours, as: .tunnel)
        owned.record(otherKind, as: .portForward)

        let killed = owned.killLeftovers(.tunnel)
        ours.waitUntilExit()

        #expect(killed == [ours.processIdentifier])
        #expect(theirs.isRunning)
        #expect(otherKind.isRunning)
        #expect(owned.entries.map(\.pid) == [otherKind.processIdentifier])
    }

    @Test("A recorded PID that now belongs to another process is not killed")
    func reusedPidIsSpared() throws {
        let owned = OwnedProcesses.temporary()
        let process = try sleeper()
        defer { process.terminate() }
        owned.record(process, as: .tunnel)
        // Same PID, different start time: as if the PID had been reused
        let entry = owned.entries[0]
        let stale = OwnedProcesses.Entry(kind: entry.kind, pid: entry.pid, name: entry.name,
                                         startedAt: entry.startedAt - 1)
        try JSONEncoder().encode([stale]).write(to: owned.file)

        #expect(owned.killLeftovers(.tunnel).isEmpty)
        #expect(process.isRunning)
        #expect(owned.entries.isEmpty)
    }

    @Test("Forgotten processes are left alone")
    func forget() throws {
        let owned = OwnedProcesses.temporary()
        let process = try sleeper()
        defer { process.terminate() }
        owned.record(process, as: .portForward)
        owned.forget(pid: process.processIdentifier)

        #expect(owned.killLeftovers(.portForward).isEmpty)
        #expect(process.isRunning)
    }
}
