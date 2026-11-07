import SwiftUI

struct TunnelStatusBadge: View {
    let tunnel: CloudflareTunnelState
    let onCopyURL: () -> Void
    let onStop: () -> Void

    var body: some View {
        HStack(spacing: Spacing.md) {
            // Main content area
            HStack(spacing: Spacing.md) {
                // Status indicator
                StatusDot(color: tunnel.status.color)

                if tunnel.status == .active, let url = tunnel.tunnelURL {
                    Text(url.shortenedTunnelURL)
                        .font(.body)
                        .foregroundStyle(.primary)
                        .lineLimit(1)
                } else if tunnel.status == .starting || tunnel.status == .stopping {
                    ProgressView()
                        .controlSize(.small)
                    Text(tunnel.status == .starting ? "Starting tunnel..." : "Stopping...")
                        .font(.body)
                        .foregroundStyle(.secondary)
                } else if tunnel.status == .error {
                    Image(systemName: "exclamationmark.triangle.fill")
                        .foregroundStyle(Theme.Colors.statusError)
                    Text(tunnel.lastError ?? "Tunnel error")
                        .font(.body)
                        .foregroundStyle(Theme.Colors.statusError)
                        .lineLimit(1)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)

            // Action buttons
            if tunnel.status == .active {
                Button {
                    onCopyURL()
                } label: {
                    Image(systemName: "doc.on.doc")
                }
                .buttonStyle(.borderless)
                .help("Copy tunnel URL")
            }

            Button {
                onStop()
            } label: {
                Image(systemName: "xmark.circle.fill")
                    .foregroundStyle(tunnel.status == .active ? .red : .secondary)
            }
            .buttonStyle(.borderless)
            .help(tunnel.status == .error ? "Dismiss" : "Stop tunnel")
        }
        .padding(.horizontal, Spacing.lg)
        .padding(.vertical, Spacing.md)
        .frame(maxWidth: .infinity)
        .background {
            RoundedRectangle(cornerRadius: Radius.sm)
                .fill(Theme.Colors.surfaceCard)
        }
        .overlay {
            RoundedRectangle(cornerRadius: Radius.sm)
                .strokeBorder(Theme.Colors.border, lineWidth: 0.5)
        }
    }
}
