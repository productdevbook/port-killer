/// ProcessGroupRow - Collapsible process group row for tree view
///
/// Displays a process group header with:
/// - Expand/collapse chevron
/// - Status indicator (active/killing)
/// - Process name with PID
/// - Port count badge
/// - Kill all ports button
///
/// - Note: Used in tree view to group multiple ports under one process.
/// - Important: Handles killing all ports in the group.

import SwiftUI

struct ProcessGroupListRow: View {
    let group: ProcessGroup
    let isExpanded: Bool
    let onToggleExpand: () -> Void
    @Environment(AppState.self) private var appState
    @State private var isHovered = false
    @State private var showConfirm = false
    @State private var isKilling = false

    var body: some View {
        HStack(spacing: 0) {
            // Indent/Expand toggle (aligned with Port column of header)
            HStack(spacing: 0) {
                Image(systemName: isExpanded ? "chevron.down" : "chevron.right")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .frame(width: 20, height: 20)
            }
            .frame(width: 70, alignment: .leading)
            .padding(.leading, Spacing.xxl)

            // Process Name (aligned with Process column of header)
            HStack(spacing: Spacing.sm) {
                // Status indicator
                StatusDot(color: isKilling ? Theme.Colors.statusWarning : Theme.Colors.statusSuccess)
                    .opacity(isKilling ? 0.3 : 1)
                    .animation(.easeInOut(duration: 0.4).repeatForever(autoreverses: true), value: isKilling)

                Text(group.processName)
                    .font(.system(.body, design: .rounded))
                    .fontWeight(.medium)
            }
            .frame(width: 150, alignment: .leading)

            // PID(s) (aligned with PID column of header)
            Text(group.pids.count == 1 ? "\(group.pids[0])" : "\(group.pids.count) PIDs")
                .font(.system(.body, design: .monospaced))
                .foregroundStyle(.secondary)
                .frame(width: 70, alignment: .leading)
                .help(group.pids.map(String.init).joined(separator: ", "))

            // Port Count Badge (aligned with Type column of header effectively)
            if !showConfirm {
                Text("\(group.ports.count) ports")
                    .font(.caption2)
                    .padding(.horizontal, Spacing.sm)
                    .padding(.vertical, Spacing.xxs)
                    .background(Color.secondary.opacity(0.1))
                    .foregroundStyle(.secondary)
                    .clipShape(Capsule())
                    .frame(width: 100, alignment: .leading)
            } else {
                Spacer().frame(width: 100)
            }

            Spacer()

            // Actions
            if showConfirm {
                HStack(spacing: Spacing.xs) {
                    Button {
                        showConfirm = false
                        isKilling = true
                        Task {
                            for port in group.ports {
                                await appState.killPort(port)
                            }
                        }
                    } label: {
                        Image(systemName: "checkmark.circle.fill")
                            .foregroundStyle(Theme.Colors.statusSuccess)
                    }
                    .buttonStyle(.plain)

                    Button {
                        showConfirm = false
                    } label: {
                        Image(systemName: "xmark.circle.fill")
                            .foregroundStyle(.secondary)
                    }
                    .buttonStyle(.plain)
                }
                .frame(width: 80)
                .padding(.trailing, Spacing.xl)
            } else {
                Button {
                    showConfirm = true
                } label: {
                    Image(systemName: "xmark.circle.fill")
                        .foregroundStyle(Theme.Colors.statusError)
                }
                .buttonStyle(.plain)
                .opacity(isHovered ? 1 : 0)
                .help("Kill Process Tree")
                .frame(width: 80)
                .padding(.trailing, Spacing.xl)
            }
        }
        .padding(.vertical, Spacing.sm)
        .background(isHovered ? Color.primary.opacity(0.05) : Color.clear)
        .contentShape(Rectangle())
        .onHover { hovering in
            isHovered = hovering
        }
        .onTapGesture {
            onToggleExpand()
        }
    }
}
