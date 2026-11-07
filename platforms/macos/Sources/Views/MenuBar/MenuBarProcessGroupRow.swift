import SwiftUI

struct MenuBarProcessGroupRow: View {
    let group: ProcessGroup
    let isExpanded: Bool
    let onToggleExpand: () -> Void
    let onKillProcess: () -> Void
    @Bindable var state: AppState
    @State private var showConfirm = false
    @State private var isHovered = false
    @State private var isKilling = false

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                Image(systemName: isExpanded ? "chevron.down" : "chevron.right").font(.caption).foregroundStyle(.secondary)
                StatusDot(color: isKilling ? Theme.Colors.statusWarning : Theme.Colors.statusSuccess, size: Sizing.statusDotSmall, glow: true)
                    .opacity(isKilling ? 0.5 : 1).animation(.easeInOut(duration: 0.3), value: isKilling)
                HStack(spacing: Spacing.xs) {
                    if group.ports.contains(where: { state.isFavorite($0.port) }) { Image(systemName: "star.fill").font(.caption2).foregroundStyle(Theme.Colors.favorite) }
                    Text(group.processName).font(.callout).fontWeight(.medium).lineLimit(1)
                    if group.ports.contains(where: { state.isWatching($0.port) }) { Image(systemName: "eye.fill").font(.caption2).foregroundStyle(Theme.Colors.watched) }
                }
                Spacer()
                Text(group.pids.count == 1 ? "PID \(group.pids[0])" : "\(group.pids.count) PIDs").font(.caption2).foregroundStyle(.secondary)
                if !(isHovered || showConfirm) {
                    Text("\(group.ports.count)").font(.caption2).foregroundStyle(.secondary).padding(.horizontal, 5).background(.tertiary.opacity(0.5)).clipShape(Capsule())
                } else if !showConfirm {
                    Button { showConfirm = true } label: { Image(systemName: "xmark.circle.fill").foregroundStyle(Theme.Colors.statusError) }.buttonStyle(.plain)
                }
                if showConfirm {
                    HStack(spacing: Spacing.xs) {
                        Button { showConfirm = false; isKilling = true; onKillProcess() } label: { Image(systemName: "checkmark.circle.fill").foregroundStyle(Theme.Colors.statusSuccess) }.buttonStyle(.plain)
                        Button { showConfirm = false } label: { Image(systemName: "xmark.circle.fill").foregroundStyle(.secondary) }.buttonStyle(.plain)
                    }
                }
            }
            .padding(.horizontal, Spacing.lg).padding(.vertical, Spacing.md)
            .background(isHovered ? Color.primary.opacity(0.05) : Color.clear)
            .contentShape(Rectangle()).onHover { isHovered = $0 }.onTapGesture { onToggleExpand() }
            if isExpanded { ForEach(group.ports) { port in MenuBarNestedPortRow(port: port, state: state) } }
        }
    }
}
