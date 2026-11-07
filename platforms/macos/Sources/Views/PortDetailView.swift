import SwiftUI

struct PortDetailView: View {
    let port: PortInfo
    @Environment(AppState.self) private var appState
    @State private var showKillConfirmation = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                // Header
                header

                Divider()

                // Details Grid
                detailsGrid

                Divider()

                // Description
                PortDescriptionEditor(port: port)

                // Tunnel exposures (only shown when ≥1 named tunnel maps to this port)
                if !exposures.isEmpty {
                    Divider()
                    exposuresSection
                }

                // Resource history from pkd (only shown once there is some)
                PortHistorySection(port: port.port)

                Divider()

                // Command
                commandSection

                Divider()

                // Actions
                actionsSection
            }
            .padding()
        }
        .confirmationDialog(
            "Kill Process",
            isPresented: $showKillConfirmation
        ) {
            Button("Kill Process", role: .destructive) {
                Task {
                    await appState.killPort(port)
                }
            }
            Button("Force Kill (SIGKILL)", role: .destructive) {
                Task {
                    await appState.killPort(port, force: true)
                }
            }
            Button("Deep Kill (+ Connections)", role: .destructive) {
                Task {
                    await appState.killPortDeep(port)
                }
            }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Are you sure you want to kill \(port.processName) on port \(String(port.port))?")
        }
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: Spacing.lg) {
            HStack(spacing: Spacing.lg) {
                IconBadge(systemName: port.processType.icon, color: port.processType.color)

                VStack(alignment: .leading, spacing: Spacing.xs) {
                    PortNameField(port: port)

                    Text("Port \(String(port.port))")
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                }

                Spacer()
            }

            HStack(spacing: Spacing.md) {
                Text(port.processType.rawValue)
                    .font(.caption)
                    .padding(.horizontal, Spacing.md)
                    .padding(.vertical, Spacing.xs)
                    .background(port.processType.color.opacity(0.2))
                    .foregroundStyle(port.processType.color)
                    .clipShape(Capsule())

                if appState.isFavorite(port.port) {
                    HStack(spacing: Spacing.xs) {
                        Image(systemName: "star.fill")
                        Text("Favorite")
                    }
                    .font(.caption)
                    .padding(.horizontal, Spacing.md)
                    .padding(.vertical, Spacing.xs)
                    .background(Theme.Colors.favorite.opacity(0.2))
                    .foregroundStyle(Theme.Colors.favorite)
                    .clipShape(Capsule())
                }

                if appState.isWatching(port.port) {
                    HStack(spacing: Spacing.xs) {
                        Image(systemName: "eye.fill")
                        Text("Watching")
                    }
                    .font(.caption)
                    .padding(.horizontal, Spacing.md)
                    .padding(.vertical, Spacing.xs)
                    .background(Theme.Colors.info.opacity(0.2))
                    .foregroundStyle(Theme.Colors.info)
                    .clipShape(Capsule())
                }

                Spacer()
            }
        }
    }

    private var detailsGrid: some View {
        VStack(alignment: .leading, spacing: Spacing.xl) {
            LazyVGrid(columns: [
                GridItem(.flexible()),
                GridItem(.flexible())
            ], alignment: .leading, spacing: Spacing.xl) {
                DetailRow(title: "Port", value: String(port.port))
                DetailRow(title: "Process", value: port.processName)
                DetailRow(title: "PID", value: String(port.pid))
                DetailRow(title: "Address", value: port.address)
                DetailRow(title: "User", value: port.user)
                DetailRow(title: "File Descriptor", value: port.fd)
                PortTypePicker(port: port)
            }

            PortFolderRow(port: port)
        }
    }

    private var exposures: [PortExposure] {
        guard port.isActive else { return [] }
        return appState.namedTunnelManager.exposures(for: port.port)
    }

    private var exposuresSection: some View {
        VStack(alignment: .leading, spacing: Spacing.md) {
            HStack(spacing: Spacing.sm) {
                Image(systemName: "globe").foregroundStyle(Theme.Colors.statusWarning)
                Text("Exposed via Cloudflare Tunnel")
                    .font(.headline)
                Spacer()
            }

            VStack(alignment: .leading, spacing: Spacing.sm) {
                ForEach(exposures, id: \.publicURL) { exposure in
                    HStack(spacing: Spacing.md) {
                        Button {
                            if let url = URL(string: exposure.publicURL) {
                                NSWorkspace.shared.open(url)
                            }
                        } label: {
                            HStack(spacing: Spacing.xs) {
                                Text(exposure.publicURL)
                                    .font(.system(.body, design: .monospaced))
                                    .foregroundStyle(Theme.Colors.info)
                                Image(systemName: "arrow.up.forward.app")
                                    .font(.caption2)
                                    .foregroundStyle(.secondary)
                            }
                        }
                        .buttonStyle(.plain)

                        Spacer()

                        Text(exposure.tunnelName)
                            .font(.caption)
                            .foregroundStyle(.secondary)

                        Button {
                            ClipboardService.copy(exposure.publicURL)
                        } label: {
                            Image(systemName: "doc.on.doc")
                                .font(.caption)
                        }
                        .buttonStyle(.borderless)
                        .help("Copy URL")
                    }
                    .padding(.horizontal, 10)
                    .padding(.vertical, Spacing.sm)
                    .background(Theme.Colors.surfaceField)
                    .clipShape(RoundedRectangle(cornerRadius: 6))
                }
            }
        }
    }

    private var commandSection: some View {
        VStack(alignment: .leading, spacing: Spacing.md) {
            HStack {
                Text("Command")
                    .font(.headline)
                Spacer()
                Button {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(port.command, forType: .string)
                } label: {
                    Label("Copy", systemImage: "doc.on.doc")
                        .font(.caption)
                }
                .buttonStyle(.bordered)
                .controlSize(.small)
            }

            Text(port.command.count > AppConstants.maxCommandLength
                ? String(port.command.prefix(AppConstants.maxCommandLength)) + "..."
                : port.command)
                .font(.system(.caption, design: .monospaced))
                .foregroundStyle(.secondary)
                .textSelection(.enabled)
                .padding(Spacing.lg)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(Theme.Colors.surfaceField)
                .clipShape(RoundedRectangle(cornerRadius: 8))
        }
    }

    private var actionsSection: some View {
        VStack(alignment: .leading, spacing: Spacing.lg) {
            Text("Actions")
                .font(.headline)

            VStack(spacing: Spacing.md) {
                FavoriteWatchButtons(portNumber: port.port, style: .labeled)

                // Tunnel section
                if port.isActive {
                    tunnelSection

                    Button(role: .destructive) {
                        showKillConfirmation = true
                    } label: {
                        Text("Kill Process")
                            .frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(Theme.Colors.danger)
                }
            }
        }
    }

    @ViewBuilder
    private var tunnelSection: some View {
        if !appState.tunnelManager.isCloudflaredInstalled {
            CloudflaredMissingBanner()
        } else if let tunnel = appState.tunnelManager.tunnelState(for: port.port) {
            TunnelStatusBadge(
                tunnel: tunnel,
                onCopyURL: {
                    appState.tunnelManager.copyURL(for: port.port)
                },
                onStop: {
                    appState.tunnelManager.stopTunnel(for: port.port)
                }
            )
        } else {
            Button {
                appState.tunnelManager.startTunnel(for: port.port, portInfoId: port.id)
            } label: {
                HStack {
                    Image(systemName: "cloud.fill")
                    Text("Share via Tunnel")
                }
                .frame(maxWidth: .infinity)
            }
            .buttonStyle(.bordered)
            .help("Create a public URL for this port via Cloudflare Tunnel")
        }
    }
}
