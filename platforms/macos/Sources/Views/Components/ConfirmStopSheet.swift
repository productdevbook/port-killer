/**
 * ConfirmStopSheet.swift
 * PortKiller
 *
 * "Stop <name>?": what the stop will do, then how (graceful, force, or
 * with the connections). The three modes are the old confirmation dialog's
 * three buttons.
 */

import SwiftUI

struct ConfirmStopSheet: View {
    enum Mode: CaseIterable {
        case graceful, force, deep

        var name: String {
            switch self {
            case .graceful: "Ask it to quit"
            case .force: "Force quit"
            case .deep: "Force quit and drop connections"
            }
        }

        var sub: String {
            switch self {
            case .graceful: "Lets the process clean up first"
            case .force: "Ends it at once, no cleanup"
            case .deep: "Also ends the processes connected to this port"
            }
        }

        var signature: String {
            switch self {
            case .graceful: "SIGTERM"
            case .force: "SIGKILL"
            case .deep: "SIGKILL +"
            }
        }
    }

    let port: PortInfo
    /// Side effects worth a notice, as plain sentences
    var warnings: [String] = []
    let onStop: (Mode) -> Void

    @Environment(\.dismiss) private var dismiss
    @State private var mode = Mode.graceful

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            SheetTitle(
                title: "Stop \(port.processName)?",
                subtitle: "It listens on :\(String(port.port)) as pid \(port.pid)."
            )

            if !warnings.isEmpty {
                VStack(spacing: 6) {
                    ForEach(warnings, id: \.self) { NoticeRow(mark: "!", text: $0, warning: true) }
                }
            }

            VStack(alignment: .leading, spacing: 6) {
                Text("How")
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundStyle(Theme.Colors.muted)
                    .padding(.bottom, 2)
                ForEach(Mode.allCases, id: \.self) { option in
                    ChoiceCard(name: option.name, sub: option.sub, signature: option.signature, selected: mode == option) {
                        mode = option
                    }
                }
            }

            SheetFooter(
                actionTitle: "Stop",
                onCancel: { dismiss() },
                onAction: {
                    onStop(mode)
                    dismiss()
                }
            )
        }
        .pkSheet(width: 480)
    }
}
