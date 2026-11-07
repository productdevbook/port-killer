import SwiftUI

struct CloudflaredMissingBanner: View {
    @Environment(AppState.self) private var appState
    @State private var isCopied = false
    @State private var isInstalling = false
    @State private var installError: String?

    private let installCommand = "brew install cloudflared"

    /// Check if Homebrew is installed
    private var brewPath: String? {
        let paths = ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"]
        return paths.first { FileManager.default.fileExists(atPath: $0) }
    }

    private var isBrewInstalled: Bool {
        brewPath != nil
    }

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: Spacing.lg) {
                Image(systemName: "cloud.fill")
                    .foregroundStyle(Theme.Colors.info)

                VStack(alignment: .leading, spacing: Spacing.xxs) {
                    Text("cloudflared Required")
                        .font(.headline)
                    if !isBrewInstalled {
                        Text("Homebrew is required. Visit brew.sh to install.")
                            .font(.caption)
                            .foregroundStyle(Theme.Colors.statusWarning)
                    } else {
                        Text("Install cloudflared to share ports via Cloudflare Tunnel")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }

                Spacer()

                // Refresh button to re-check installation
                Button {
                    appState.tunnelManager.recheckInstallation()
                } label: {
                    Image(systemName: "arrow.clockwise")
                }
                .buttonStyle(.plain)
                .help("Check if installed")

                if isBrewInstalled {
                    // Copy command button
                    Button {
                        ClipboardService.copy(installCommand)
                        isCopied = true
                        Task {
                            try? await Task.sleep(for: .seconds(2))
                            isCopied = false
                        }
                    } label: {
                        Image(systemName: isCopied ? "checkmark" : "doc.on.doc")
                    }
                    .buttonStyle(.bordered)
                    .help(isCopied ? "Copied!" : "Copy command")

                    // Install button
                    Button {
                        installCloudflared()
                    } label: {
                        if isInstalling {
                            ProgressView()
                                .scaleEffect(0.7)
                                .frame(width: 16, height: 16)
                            Text("Installing...")
                        } else {
                            Label("Install", systemImage: "arrow.down.circle")
                        }
                    }
                    .buttonStyle(.borderedProminent)
                    .disabled(isInstalling)
                } else {
                    // Open brew.sh button
                    Button {
                        if let url = URL(string: "https://brew.sh") {
                            NSWorkspace.shared.open(url)
                        }
                    } label: {
                        Label("Get Homebrew", systemImage: "safari")
                    }
                    .buttonStyle(.borderedProminent)
                }
            }
            .padding(Spacing.lg)

            // Error message
            if let error = installError {
                HStack {
                    Image(systemName: "exclamationmark.triangle.fill")
                        .foregroundStyle(Theme.Colors.statusError)
                    Text(error)
                        .font(.caption)
                        .foregroundStyle(Theme.Colors.statusError)
                    Spacer()
                    Button("Dismiss") {
                        installError = nil
                    }
                    .font(.caption)
                    .buttonStyle(.plain)
                }
                .padding(.horizontal, Spacing.lg)
                .padding(.bottom, Spacing.md)
            }
        }
        .background(Theme.Colors.link.opacity(0.1))
        .overlay(
            Rectangle()
                .fill(Theme.Colors.link)
                .frame(height: 2),
            alignment: .top
        )
    }

    private func installCloudflared() {
        guard let brewPath = brewPath else { return }

        isInstalling = true
        installError = nil

        Task {
            let result = await ProcessExecutor.run(brewPath, arguments: ["install", "cloudflared"])
            isInstalling = false
            guard let result else {
                installError = "Failed to run brew"
                return
            }
            if result.succeeded {
                appState.tunnelManager.recheckInstallation()
            } else {
                let combined = result.standardOutput + result.standardError
                let errorOutput = combined.isEmpty ? "Unknown error" : combined
                installError = "Installation failed: \(errorOutput.prefix(100))"
            }
        }
    }
}
