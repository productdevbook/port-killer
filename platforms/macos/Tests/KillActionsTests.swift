import Foundation
import Testing
@testable import PortKiller

/// Kill All acts on what the user sees, and Force Kill really forces
@MainActor
struct KillActionsTests {

    actor RecordingScanner: PortScannerProtocol {
        var graceful: [Int] = []
        var forced: [Int] = []
        func scanPorts() async -> [PortInfo] { [] }
        func killProcess(pid: Int, force: Bool) async -> Bool {
            if force { forced.append(pid) } else { graceful.append(pid) }
            return true
        }
        func killProcessGracefully(pid: Int) async -> Bool {
            graceful.append(pid)
            return true
        }
        func findEstablishedPids(for port: Int) async -> Set<Int> { [] }
    }

    static func port(_ port: Int, pid: Int) -> PortInfo {
        PortInfo(port: port, pid: pid, processName: "node", address: "*:\(port)", user: "me",
                 command: "node", fd: "\(port)", workingDirectory: nil, isActive: true, processType: .development)
    }

    @Test("Kill All kills only the given ports, each process once, skipping placeholders")
    func killAllScope() async {
        let scanner = RecordingScanner()
        let state = AppState(scanner: scanner)
        state.stopAutoRefresh()
        await state.killAll([Self.port(3000, pid: 10), Self.port(3001, pid: 10), Self.port(4000, pid: 20), .inactive(port: 5000)])
        #expect(await scanner.graceful == [10, 20])
        #expect(await scanner.forced.isEmpty)
    }

    @Test("Force Kill sends SIGKILL instead of the graceful path")
    func forceKill() async {
        let scanner = RecordingScanner()
        let state = AppState(scanner: scanner)
        state.stopAutoRefresh()
        await state.killPort(Self.port(3000, pid: 42), force: true)
        await state.killPort(Self.port(3001, pid: 43))
        #expect(await scanner.forced == [42])
        #expect(await scanner.graceful == [43])
    }
}

/// ⌘K finds pages and per-port actions by any words of their title
@MainActor
struct CommandPaletteTests {
    @Test("Lists pages, then show / kill / open / share for each running port")
    func items() {
        let state = AppState(scanner: KillActionsTests.RecordingScanner())
        state.stopAutoRefresh()
        state.ports = [KillActionsTests.port(3000, pid: 10), .inactive(port: 5000)]
        let items = PaletteItem.all(for: state)
        #expect(items.contains { $0.title == "Go to Settings" })
        #expect(!items.contains { $0.title == "Go to Services" }, "Services needs pkd")
        #expect(items.filter { $0.title.contains(":3000") }.count == 4)
        #expect(!items.contains { $0.title.contains(":5000") })

        state.daemonAvailable = true
        #expect(PaletteItem.all(for: state).contains { $0.title == "Go to Automations" })
    }

    @Test("Every word must match, in any order")
    func matching() {
        let item = PaletteItem(id: "k", title: "Kill :3000 node", subtitle: "pid 10", icon: "x", action: .refresh)
        #expect(item.matches("kill 3000"))
        #expect(item.matches("NODE kill"))
        #expect(item.matches("pid 10"))
        #expect(!item.matches("kill 4000"))
    }
}
