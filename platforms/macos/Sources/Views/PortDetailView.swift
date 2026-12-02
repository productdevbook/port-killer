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
            .padding(18)
        }
        .background(Theme.Colors.surfaceCard)
        .sheet(isPresented: $showKillConfirmation) {
            ConfirmStopSheet(port: port, warnings: stopWarnings) { mode in
                Task {
                    switch mode {
                    case .graceful: await appState.killPort(port)
                    case .force: await appState.killPort(port, force: true)
                    case .deep: await appState.killPortDeep(port)
                    }
                }
            }
        }
    }

    /// What else stopping this port takes down
    private var stopWarnings: [String] {
        var notes: [String] = []
        for exposure in exposures {
            notes.append("Public link \(exposure.publicURL.shortenedTunnelURL) goes offline.")
        }
        if appState.tunnelManager.tunnelState(for: port.port) != nil {
            notes.append("The quick tunnel on :\(String(port.port)) stops serving.")
        }
        return notes
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: 6) {
            PortNameField(port: port)

            Text("\(port.processName) · :\(String(port.port))\(port.pid > 0 ? " · pid \(port.pid)" : "")")
                .font(.system(size: 12, weight: .medium, design: .monospaced))
                .foregroundStyle(Theme.Colors.muted)

            HStack(spacing: Spacing.sm) {
                chip(port.processType.rawValue, ChipColors(bg: Theme.Colors.surfaceField, fg: Theme.Colors.chipLocal.fg))

                if appState.isFavorite(port.port) {
                    chip("Favorite", Theme.Colors.kindClash, icon: "star.fill")
                }

                if appState.isWatching(port.port) {
                    chip("Watching", Theme.Colors.chipTailnet, icon: "eye.fill")
                }
            }
            .padding(.top, 2)
        }
    }

    private func chip(_ text: String, _ colors: ChipColors, icon: String? = nil) -> some View {
        HStack(spacing: Spacing.xs) {
            if let icon { Image(systemName: icon) }
            Text(text)
        }
        .font(.system(size: 11, weight: .semibold))
        .padding(.horizontal, 8)
        .frame(height: 22)
        .foregroundStyle(colors.fg)
        .background(RoundedRectangle(cornerRadius: Radius.sm).fill(colors.bg))
    }

    private var detailsGrid: some View {
        VStack(alignment: .leading, spacing: 18) {
            HStack(spacing: Spacing.md) {
                StatTile(value: ":\(String(port.port))", caption: "Port")
                StatTile(value: port.pid > 0 ? String(port.pid) : "—", caption: "PID")
                StatTile(value: port.user, caption: "User")
            }

            VStack(alignment: .leading, spacing: 9) {
                kv("Process", port.processName)
                kv("Address", port.address)
                kv("Descriptor", port.fd)
                PortTypePicker(port: port)
            }

            PortFolderRow(port: port)
        }
    }

    private func kv(_ key: String, _ value: String) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: Spacing.lg) {
            Text(key)
                .foregroundStyle(Theme.Colors.muted)
                .frame(width: 76, alignment: .leading)
            Text(value.isEmpty ? "—" : value)
                .font(.system(size: 12, design: .monospaced))
                .textSelection(.enabled)
            Spacer(minLength: 0)
        }
        .font(.system(size: 12))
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
                SectionLabel("Command")
                Spacer()
                Button {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(port.command, forType: .string)
                } label: {
                    Label("Copy", systemImage: "doc.on.doc")
                        .font(.caption)
                }
                .buttonStyle(.pk(.secondary))
            }

            Text(port.command.count > AppConstants.maxCommandLength
                ? String(port.command.prefix(AppConstants.maxCommandLength)) + "..."
                : port.command)
                .font(.system(size: 12, weight: .medium, design: .monospaced))
                .foregroundStyle(Theme.Colors.ink)
                .textSelection(.enabled)
                .padding(Spacing.lg)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(Theme.Colors.surfaceField)
                .clipShape(RoundedRectangle(cornerRadius: 8))
        }
    }

    private var actionsSection: some View {
        VStack(alignment: .leading, spacing: Spacing.lg) {
            SectionLabel("Actions")

            VStack(spacing: Spacing.md) {
                FavoriteWatchButtons(portNumber: port.port, style: .labeled)

                // Tunnel section
                if port.isActive {
                    tunnelSection

                    Button {
                        showKillConfirmation = true
                    } label: {
                        Text("Kill process")
                            .frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.pk(.primary, height: 36, fullWidth: true))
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
            .buttonStyle(.pk(.secondary, height: 36, fullWidth: true))
            .help("Create a public URL for this port via Cloudflare Tunnel")
        }
    }
}
