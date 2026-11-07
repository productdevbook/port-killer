/**
 * PortHistorySection.swift
 * PortKiller
 *
 * The last hour of a port as pkd recorded it: CPU, memory, open
 * connections and traffic, one point a minute. Hidden without pkd or before it has
 * two points to draw.
 */

import Charts
import SwiftUI

struct PortHistorySection: View {
    let port: Int

    @State private var samples: [PKDSample] = []

    var body: some View {
        Group {
            if samples.count >= 2 {
                PortHistoryCharts(samples: samples)
            }
        }
        .task(id: port) {
            while !Task.isCancelled {
                await load()
                try? await Task.sleep(for: .seconds(60))
            }
        }
    }

    private func load() async {
        let client = PKDClient()
        let port = port
        let samples = await Task.detached(priority: .utility) { () -> [PKDSample]? in
            try? client.call("history.get", PKDHistoryQuery.last(60, port: port))
        }.value
        self.samples = samples ?? []
    }
}

struct PortHistoryCharts: View {
    let samples: [PKDSample]

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.lg) {
            Text("Last Hour")
                .font(.headline)
            MetricChart(title: "CPU", samples: samples, value: \.cpuPercent, minimumTop: 5) {
                String(format: "%.1f%%", $0)
            }
            MetricChart(title: "Memory", samples: samples, value: { Double($0.rssBytes) }, minimumTop: 64 * 1_048_576) {
                ByteCountFormatter.string(fromByteCount: Int64($0), countStyle: .memory)
            }
            MetricChart(title: "Connections", samples: samples, value: { Double($0.connections) }, minimumTop: 4) {
                String(Int($0.rounded()))
            }
            // Only where pkd can count bytes (macOS and Linux)
            if samples.contains(where: { $0.traffic > 0 }) {
                MetricChart(title: "Traffic", samples: samples, value: { Double($0.traffic) }, minimumTop: 64 * 1024) {
                    ByteCountFormatter.string(fromByteCount: Int64($0), countStyle: .binary) + "/min"
                }
            }
        }
    }
}

/// One measure over time: latest and peak above a thin line, with a
/// crosshair that reads out the hovered minute
private struct MetricChart: View {
    let title: String
    let samples: [PKDSample]
    let value: (PKDSample) -> Double
    /// The axis reaches at least this high, so noise near zero stays flat
    let minimumTop: Double
    let format: (Double) -> String

    @State private var hovered: Date?

    /// From zero, with headroom over the peak
    private var top: Double {
        max(minimumTop, (samples.map(value).max() ?? 0) * 1.25)
    }

    private var point: PKDSample? {
        guard let hovered else { return nil }
        return samples.min { abs($0.date.timeIntervalSince(hovered)) < abs($1.date.timeIntervalSince(hovered)) }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.xs) {
            HStack(alignment: .firstTextBaseline, spacing: Spacing.sm) {
                Text(title)
                    .textStyle(.rowTitle)
                Spacer()
                if let point {
                    Text(point.date, format: .dateTime.hour().minute())
                        .textStyle(.metadata)
                        .foregroundStyle(.secondary)
                    Text(format(value(point)))
                        .textStyle(.metadata)
                } else if let last = samples.last {
                    Text("now \(format(value(last)))")
                        .textStyle(.metadata)
                    Text("peak \(format(samples.map(value).max() ?? 0))")
                        .textStyle(.metadata)
                        .foregroundStyle(.secondary)
                }
            }

            Chart {
                ForEach(samples) { sample in
                    AreaMark(x: .value("Time", sample.date), y: .value(title, value(sample)))
                        .foregroundStyle(Theme.Colors.link.opacity(0.12))
                        .interpolationMethod(.monotone)
                    LineMark(x: .value("Time", sample.date), y: .value(title, value(sample)))
                        .foregroundStyle(Theme.Colors.link)
                        .lineStyle(StrokeStyle(lineWidth: 2))
                        .interpolationMethod(.monotone)
                }
                if let point {
                    RuleMark(x: .value("Time", point.date))
                        .foregroundStyle(.secondary.opacity(0.5))
                    PointMark(x: .value("Time", point.date), y: .value(title, value(point)))
                        .foregroundStyle(Theme.Colors.link)
                        .symbolSize(64)
                }
            }
            .chartYScale(domain: 0...top)
            .chartXSelection(value: $hovered)
            .chartYAxis(.hidden)
            .chartXAxis {
                AxisMarks(values: .stride(by: .minute, count: 15)) {
                    AxisValueLabel(format: .dateTime.hour().minute())
                }
            }
            .frame(height: 56)
        }
    }
}
