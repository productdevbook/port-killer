/**
 * CompareSheet.swift
 * PortKiller
 *
 * Watch two or more ports side by side while you put load on them, then
 * read CPU, memory and connections for each, and save a share card (the
 * bundled `pk card`). PortKiller only observes; the load is yours.
 */

import AppKit
import SwiftUI
import UniformTypeIdentifiers

struct CompareSheet: View {
    @Environment(AppState.self) private var appState
    @Environment(\.dismiss) private var dismiss

    private enum Phase: Equatable {
        case choosing
        case watching(until: Date)
        case done(PKDCompareReport)
        case failed(String)
    }

    @State private var phase = Phase.choosing
    @State private var chosen: Set<Int> = []
    @State private var seconds = 30
    @State private var square = false

    /// One entry per listening port, named by its process
    private var candidates: [(port: Int, name: String)] {
        var seen = Set<Int>()
        return appState.ports
            .filter { $0.isActive && seen.insert($0.port).inserted }
            .sorted { $0.port < $1.port }
            .map { ($0.port, $0.processName) }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.lg) {
            Text("Compare Ports")
                .font(.title3.weight(.semibold))

            switch phase {
            case .choosing: choosing
            case .watching(let until): watching(until)
            case .done(let report): result(report)
            case .failed(let message):
                AlertBanner(icon: "exclamationmark.triangle.fill", title: "Compare failed", message: message, tint: Theme.Colors.statusError)
            }

            HStack {
                Spacer()
                Button(phase == .choosing ? "Cancel" : "Close") { dismiss() }
                    .keyboardShortcut(.cancelAction)
                if phase == .choosing {
                    Button("Start") { start() }
                        .keyboardShortcut(.defaultAction)
                        .disabled(chosen.count < 2 || chosen.count > 8)
                }
            }
        }
        .padding(Spacing.xl)
        .frame(width: 520)
    }

    private var choosing: some View {
        VStack(alignment: .leading, spacing: Spacing.md) {
            Text("Pick 2 to 8 ports, start, then put the same load on each (a benchmark, a test run).")
                .textStyle(.rowSubtitle)
                .foregroundStyle(.secondary)
            List(candidates, id: \.port) { candidate in
                Toggle(isOn: Binding(
                    get: { chosen.contains(candidate.port) },
                    set: { on in
                        if on { chosen.insert(candidate.port) } else { chosen.remove(candidate.port) }
                    }
                )) {
                    HStack {
                        Text(verbatim: ":\(candidate.port)")
                            .textStyle(.portNumber)
                        Text(candidate.name)
                            .foregroundStyle(.secondary)
                    }
                }
            }
            .frame(height: 220)
            Picker("Watch for", selection: $seconds) {
                Text("15 s").tag(15)
                Text("30 s").tag(30)
                Text("1 min").tag(60)
                Text("5 min").tag(300)
            }
            .pickerStyle(.segmented)
        }
    }

    private func watching(_ until: Date) -> some View {
        VStack(alignment: .leading, spacing: Spacing.md) {
            Text("Watching \(chosen.sorted().map { ":\($0)" }.joined(separator: ", ")). Put your load on them now.")
            ProgressView(timerInterval: Date.now...until, countsDown: true)
        }
    }

    private func showsTraffic(_ report: PKDCompareReport) -> Bool {
        report.rows.contains { $0.traffic > 0 }
    }

    private func result(_ report: PKDCompareReport) -> some View {
        VStack(alignment: .leading, spacing: Spacing.md) {
            Grid(alignment: .leading, horizontalSpacing: Spacing.lg, verticalSpacing: Spacing.sm) {
                GridRow {
                    Text("")
                    Text("CPU avg")
                    Text("CPU p95")
                    Text("Memory peak")
                    Text("Conns peak")
                    if showsTraffic(report) {
                        Text("Traffic")
                    }
                }
                .textStyle(.rowSubtitle)
                .foregroundStyle(.secondary)
                ForEach(report.rows) { row in
                    GridRow {
                        VStack(alignment: .leading) {
                            Text(verbatim: ":\(row.port)")
                                .textStyle(.portNumber)
                            Text(row.service ?? row.runtime)
                                .textStyle(.footnote)
                                .foregroundStyle(.secondary)
                        }
                        Text(String(format: "%.1f%%", row.cpuPercent.avg))
                        Text(String(format: "%.1f%%", row.cpuPercent.p95))
                        Text(ByteCountFormatter.string(fromByteCount: Int64(row.rssBytes.max), countStyle: .memory))
                        Text(String(Int(row.connections.max)))
                        if showsTraffic(report) {
                            Text(ByteCountFormatter.string(fromByteCount: row.traffic, countStyle: .binary))
                        }
                    }
                    .textStyle(.metadata)
                }
            }
            if report.rows.contains(where: { $0.restarts > 0 }) {
                Text("A port changed process during the run; its numbers mix both.")
                    .textStyle(.footnote)
                    .foregroundStyle(Theme.Colors.statusWarning)
            }
            if DaemonSync.pk != nil {
                HStack {
                    Toggle("Square card", isOn: $square)
                    Spacer()
                    Button("Save Share Card…") { saveCard(report) }
                }
            }
        }
    }

    private func start() {
        let ports = chosen.sorted()
        let seconds = seconds
        phase = .watching(until: .now.addingTimeInterval(TimeInterval(seconds)))
        Task {
            var client = PKDClient()
            client.timeout = TimeInterval(seconds + 15)
            let result = await Task.detached(priority: .userInitiated) { () -> Result<PKDCompareReport, PKDError> in
                do {
                    return .success(try client.call("compare.watch", PKDCompareWatch(ports: ports, durationMs: seconds * 1000)))
                } catch let error as PKDError {
                    return .failure(error)
                } catch {
                    return .failure(.io(error.localizedDescription))
                }
            }.value
            switch result {
            case .success(let report): phase = .done(report)
            case .failure(let error): phase = .failed(error.message)
            }
        }
    }

    private func saveCard(_ report: PKDCompareReport) {
        guard let pk = DaemonSync.pk else { return }
        let panel = NSSavePanel()
        panel.allowedContentTypes = [.svg]
        panel.nameFieldStringValue = "portkiller-compare.svg"
        guard panel.runModal() == .OK, let out = panel.url else { return }
        do {
            let json = FileManager.default.temporaryDirectory.appending(path: "portkiller-compare-\(UUID().uuidString).json")
            try report.json().write(to: json)
            defer { try? FileManager.default.removeItem(at: json) }
            let process = Process()
            process.executableURL = pk
            process.arguments = ["card", json.path, "-o", out.path] + (square ? ["--square"] : [])
            process.standardOutput = FileHandle.nullDevice
            process.standardError = FileHandle.nullDevice
            try process.run()
            process.waitUntilExit()
            if process.terminationStatus == 0 {
                NSWorkspace.shared.activateFileViewerSelecting([out])
            } else {
                phase = .failed("pk card exited with \(process.terminationStatus)")
            }
        } catch {
            phase = .failed(error.localizedDescription)
        }
    }
}
