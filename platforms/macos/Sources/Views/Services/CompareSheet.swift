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
        VStack(alignment: .leading, spacing: 16) {
            SheetTitle(title: "Compare ports", subtitle: phase == .choosing
                ? "Pick 2 to 8 ports, start, then put the same load on each (a benchmark, a test run)."
                : nil)

            switch phase {
            case .choosing: choosing
            case .watching(let until): watching(until)
            case .done(let report): result(report)
            case .failed(let message):
                AlertBanner(icon: "exclamationmark.triangle.fill", title: "Compare failed", message: message, tint: Theme.Colors.statusError)
                    .clipShape(RoundedRectangle(cornerRadius: Radius.card))
            }

            HStack(spacing: 8) {
                if chosen.count > 0 && phase == .choosing {
                    Text("\(chosen.count) selected")
                        .font(.system(size: 13, weight: .semibold))
                        .foregroundStyle(Theme.Colors.muted)
                }
                Spacer()
                Button(phase == .choosing ? "Cancel" : "Close") { dismiss() }
                    .buttonStyle(.pk(.secondary, height: 40))
                    .keyboardShortcut(.cancelAction)
                if phase == .choosing {
                    Button("Compare") { start() }
                        .buttonStyle(.pk(.primary, height: 40))
                        .keyboardShortcut(.defaultAction)
                        .disabled(chosen.count < 2 || chosen.count > 8)
                }
            }
        }
        .pkSheet(width: 600)
    }

    /// One color per compared port, in selection order
    private static let palette: [Color] = [
        Color(nsColor: NSColor(hex: 0x3987E5)), Color(nsColor: NSColor(hex: 0xD95926)),
        Color(nsColor: NSColor(hex: 0x199E70)), Color(nsColor: NSColor(hex: 0x9B6AE0)),
        Color(nsColor: NSColor(hex: 0xE0A41B)), Color(nsColor: NSColor(hex: 0xD6457A)),
        Color(nsColor: NSColor(hex: 0x4FB0C6)), Color(nsColor: NSColor(hex: 0x7A8B99)),
    ]

    private func swatch(_ port: Int) -> Color {
        let index = chosen.sorted().firstIndex(of: port) ?? 0
        return Self.palette[index % Self.palette.count]
    }

    private var choosing: some View {
        VStack(alignment: .leading, spacing: Spacing.lg) {
            PageCard {
                ScrollView {
                    VStack(spacing: 0) {
                        ForEach(Array(candidates.enumerated()), id: \.element.port) { index, candidate in
                            if index > 0 { Divider().overlay(Theme.Colors.divider) }
                            let on = chosen.contains(candidate.port)
                            Button {
                                if on { chosen.remove(candidate.port) } else { chosen.insert(candidate.port) }
                            } label: {
                                HStack(spacing: 14) {
                                    Image(systemName: on ? "checkmark.square.fill" : "square")
                                        .foregroundStyle(on ? Theme.Colors.ink : Theme.Colors.muted)
                                    RoundedRectangle(cornerRadius: 3)
                                        .fill(on ? swatch(candidate.port) : Theme.Colors.border)
                                        .frame(width: 10, height: 10)
                                    Text(verbatim: ":\(candidate.port)")
                                        .font(.system(size: 14, weight: .bold, design: .monospaced))
                                        .frame(width: 64, alignment: .leading)
                                    Text(candidate.name)
                                        .font(.system(size: 14, weight: .semibold))
                                    Spacer()
                                }
                                .padding(.horizontal, 16)
                                .frame(minHeight: 46)
                                .background(on ? Theme.Colors.rowAccent : Color.clear)
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }
                .frame(height: 240)
            }

            HStack(spacing: 10) {
                SectionLabel("Watch for")
                Spacer()
                ForEach([(15, "15 s"), (30, "30 s"), (60, "1 min"), (300, "5 min")], id: \.0) { option in
                    FilterPill(label: option.1, selected: seconds == option.0) { seconds = option.0 }
                }
            }
        }
    }

    private func watching(_ until: Date) -> some View {
        PageCard {
            VStack(alignment: .leading, spacing: Spacing.md) {
                HStack(spacing: 8) {
                    StatusDot(color: Theme.Colors.statusSuccess)
                    Text("Live · watching \(chosen.sorted().map { ":\($0)" }.joined(separator: ", ")). Put your load on them now.")
                        .font(.system(size: 13))
                }
                ProgressView(timerInterval: Date.now...until, countsDown: true)
            }
            .padding(Spacing.xl)
        }
    }

    private func showsTraffic(_ report: PKDCompareReport) -> Bool {
        report.rows.contains { $0.traffic > 0 }
    }

    private func result(_ report: PKDCompareReport) -> some View {
        VStack(alignment: .leading, spacing: Spacing.lg) {
            PageCard {
                Grid(alignment: .leading, horizontalSpacing: Spacing.lg, verticalSpacing: 10) {
                    GridRow {
                        Text("Port")
                        Text("CPU avg")
                        Text("CPU p95")
                        Text("Memory peak")
                        Text("Conns peak")
                        if showsTraffic(report) {
                            Text("Traffic")
                        }
                    }
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundStyle(Theme.Colors.muted)
                    Divider().overlay(Theme.Colors.divider)
                    ForEach(report.rows) { row in
                        GridRow {
                            HStack(spacing: 8) {
                                RoundedRectangle(cornerRadius: 3)
                                    .fill(swatch(row.port))
                                    .frame(width: 9, height: 9)
                                VStack(alignment: .leading, spacing: 0) {
                                    Text(verbatim: ":\(row.port)")
                                        .font(.system(size: 14, weight: .bold, design: .monospaced))
                                    Text(row.service ?? row.runtime)
                                        .font(.system(size: 11))
                                        .foregroundStyle(Theme.Colors.muted)
                                }
                            }
                            Text(String(format: "%.1f%%", row.cpuPercent.avg))
                            Text(String(format: "%.1f%%", row.cpuPercent.p95))
                            Text(ByteCountFormatter.string(fromByteCount: Int64(row.rssBytes.max), countStyle: .memory))
                            Text(String(Int(row.connections.max)))
                            if showsTraffic(report) {
                                Text(ByteCountFormatter.string(fromByteCount: row.traffic, countStyle: .binary))
                            }
                        }
                        .font(.system(size: 13, weight: .medium, design: .monospaced))
                    }
                }
                .padding(Spacing.xl)
            }
            if report.rows.contains(where: { $0.restarts > 0 }) {
                NoticeRow(mark: "!", text: "A port changed process during the run; its numbers mix both.", warning: true)
            }
            if DaemonSync.pk != nil {
                HStack {
                    Toggle("Square card", isOn: $square)
                    Spacer()
                    Button("Save share card…") { saveCard(report) }
                        .buttonStyle(.pk(.secondary, height: 36))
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
