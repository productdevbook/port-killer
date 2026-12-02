import Foundation
import Darwin

// MARK: - Process Manager Actor

actor PortForwardProcessManager {
    // MARK: - Internal Properties (for extensions)

    var processes: [UUID: [PortForwardProcessType: Process]] = [:]
    var outputTasks: [UUID: [PortForwardProcessType: Task<Void, Never>]] = [:]
    var connectionErrors: [UUID: Date] = [:]
    var logHandlers: [UUID: LogHandler] = [:]
    var portConflictHandlers: [UUID: PortConflictHandler] = [:]

    /// Where started kubectl and socat processes are recorded, so cleanup
    /// stops only those (#131)
    nonisolated let owned: OwnedProcesses

    init(owned: OwnedProcesses = .shared) {
        self.owned = owned
    }

    // MARK: - Handler Management

    func setLogHandler(for id: UUID, handler: @escaping LogHandler) {
        logHandlers[id] = handler
    }

    func setPortConflictHandler(for id: UUID, handler: @escaping PortConflictHandler) {
        portConflictHandlers[id] = handler
    }

    // MARK: - Output Reading

    func startReadingOutput(pipe: Pipe, id: UUID, type: PortForwardProcessType) {
        outputTasks[id]?[type]?.cancel()

        let task = Task { [weak self] in
            let handle = pipe.fileHandleForReading

            // Use async bytes stream for non-blocking read
            // This avoids potential deadlock from blocking availableData calls
            do {
                for try await line in handle.bytes.lines {
                    guard !Task.isCancelled else { break }

                    let trimmedLine = line.trimmingCharacters(in: .whitespacesAndNewlines)
                    guard !trimmedLine.isEmpty else { continue }

                    let isError = PortForwardOutputParser.isErrorLine(trimmedLine)

                    if isError {
                        await self?.markConnectionError(id: id)
                    }

                    if let port = PortForwardOutputParser.detectPortConflict(in: trimmedLine) {
                        if let handler = await self?.portConflictHandlers[id] {
                            handler(port)
                        }
                    }

                    if let handler = await self?.logHandlers[id] {
                        handler(trimmedLine, type, isError)
                    }
                }
            } catch {
                // Stream ended or was cancelled - this is expected when process terminates
            }
        }

        if outputTasks[id] == nil {
            outputTasks[id] = [:]
        }
        outputTasks[id]?[type] = task
    }

    // MARK: - Error Tracking

    func markConnectionError(id: UUID) {
        connectionErrors[id] = Date()
    }

    func hasRecentError(for id: UUID, within seconds: TimeInterval = 10) -> Bool {
        guard let errorTime = connectionErrors[id] else { return false }
        return Date().timeIntervalSince(errorTime) < seconds
    }

    func clearError(for id: UUID) {
        connectionErrors.removeValue(forKey: id)
    }

    // MARK: - Process Lifecycle

    func killProcesses(for id: UUID) {
        if let tasks = outputTasks[id] {
            for (_, task) in tasks {
                task.cancel()
            }
        }
        outputTasks[id] = nil

        guard let procs = processes[id] else { return }

        for (_, process) in procs {
            owned.forget(pid: process.processIdentifier)
            if process.isRunning {
                process.terminate()
            }
        }
        processes[id] = nil
        connectionErrors.removeValue(forKey: id)
        // Drop stored handler closures so they can't outlive the connection. Callers that
        // immediately reconnect re-register fresh handlers; this keeps the cleanup correct
        // even for callers that don't.
        logHandlers.removeValue(forKey: id)
        portConflictHandlers.removeValue(forKey: id)

        let scriptPath = "/tmp/pf-wrapper-\(id.uuidString).sh"
        try? FileManager.default.removeItem(atPath: scriptPath)
    }

    func isProcessRunning(for id: UUID, type: PortForwardProcessType) -> Bool {
        processes[id]?[type]?.isRunning ?? false
    }

    func isPortOpen(port: Int) -> Bool {
        PortHealthChecker.isPortOpen(port: port)
    }

    /// Force-stops every kubectl and socat this app started, in this session
    /// or one that crashed. Port-forwards started by anyone else are left alone
    func killAllPortForwarderProcesses() async {
        owned.killLeftovers(.portForward)

        try? await Task.sleep(for: .milliseconds(500))

        processes.removeAll()
        for (_, tasks) in outputTasks {
            for (_, task) in tasks { task.cancel() }
        }
        outputTasks.removeAll()
        connectionErrors.removeAll()
        logHandlers.removeAll()
        portConflictHandlers.removeAll()
    }
}
