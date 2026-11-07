import SwiftUI

struct MenuBarTunnelRow: View {
    let tunnel: CloudflareTunnelState
    @Bindable var state: AppState
    @State private var isHovered = false
    @State private var isCopied = false

    var body: some View {
        HStack(spacing: 10) {
            StatusDot(color: tunnel.status.color, size: Sizing.statusDotSmall, glow: tunnel.status == .active)
            Text(":" + String(tunnel.port))
                .textStyle(.portNumber)
                .frame(width: 55, alignment: .leading)

            if let url = tunnel.tunnelURL {
                Text(url.shortenedTunnelURL)
                    .font(.caption)
                    .foregroundStyle(Theme.Colors.info)
                    .lineLimit(1)
            } else if tunnel.status == .starting {
                Text("Starting...")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            } else if tunnel.status == .error {
                Text("Error")
                    .font(.caption)
                    .foregroundStyle(Theme.Colors.statusError)
            }

            Spacer()

            if tunnel.status == .active, tunnel.tunnelURL != nil {
                Button {
                    if let url = tunnel.tunnelURL {
                        ClipboardService.copy(url)
                        isCopied = true
                        Task {
                            try? await Task.sleep(for: .seconds(1))
                            isCopied = false
                        }
                    }
                } label: {
                    Image(systemName: isCopied ? "checkmark" : "doc.on.doc")
                        .font(.caption)
                }
                .buttonStyle(.bordered).controlSize(.small)
                .opacity(isHovered ? 1 : 0.6)
            } else if tunnel.status == .starting {
                ProgressView().scaleEffect(0.5).frame(width: 16, height: 16)
            }

            Button {
                state.tunnelManager.stopTunnel(id: tunnel.id)
            } label: {
                Image(systemName: "xmark.circle.fill")
                    .font(.caption)
                    .foregroundStyle(Theme.Colors.statusError)
            }
            .buttonStyle(.plain)
            .opacity(isHovered ? 1 : 0.6)
        }
        .padding(.horizontal, Spacing.lg).padding(.vertical, Spacing.md)
        .background(isHovered ? Color.primary.opacity(0.05) : Color.clear)
        .contentShape(Rectangle())
        .onHover { isHovered = $0 }
        .contextMenu {
            if tunnel.status == .active, let url = tunnel.tunnelURL {
                Button {
                    ClipboardService.copy(url)
                } label: {
                    Label("Copy URL", systemImage: "doc.on.doc")
                }
                Button {
                    if let tunnelURL = URL(string: url) {
                        NSWorkspace.shared.open(tunnelURL)
                    }
                } label: {
                    Label("Open in Browser", systemImage: "globe.fill")
                }
                Divider()
            }
            Button(role: .destructive) {
                state.tunnelManager.stopTunnel(id: tunnel.id)
            } label: {
                Label("Stop Tunnel", systemImage: "stop.fill")
            }
        }
    }
}
