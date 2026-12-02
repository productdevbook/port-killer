/// PortForwardingSettingsSection - Port forwarding dependencies settings
///
/// Displays port forwarding settings including:
/// - kubectl path and custom path input
/// - socat path and custom path input
/// - Auto-start and notification toggles

import SwiftUI
import Defaults

struct PortForwardingSettingsSection: View {
    @AppStorage("portForwardAutoStart") private var autoStart = false
    @AppStorage("portForwardShowNotifications") private var showNotifications = true

    var body: some View {
        SettingsGroup("Port Forwarding", icon: "point.3.connected.trianglepath.dotted") {
            VStack(spacing: 0) {
                // Auto-start toggle
                SettingsToggleRow(
                    title: "Auto-start connections",
                    subtitle: "Start all connections when app launches",
                    isOn: $autoStart
                )

                SettingsDivider()

                SettingsToggleRow(
                    title: "Connection notifications",
                    subtitle: "Notify when a forward connects or drops",
                    isOn: $showNotifications
                )

                SettingsDivider()

                // kubectl dependency
                DependencySettingsRow(
                    name: "kubectl",
                    dependency: DependencyChecker.shared.kubectl,
                    autoPath: DependencyChecker.shared.kubectl.installedPath,
                    customPathKey: .customKubectlPath
                )

                SettingsDivider()

                // socat dependency
                DependencySettingsRow(
                    name: "socat",
                    dependency: DependencyChecker.shared.socat,
                    autoPath: DependencyChecker.shared.socat.installedPath,
                    customPathKey: .customSocatPath
                )
            }
        }
    }
}

// MARK: - Dependency Settings Row

private struct DependencySettingsRow: View {
    let name: String
    let dependency: PortForwardDependency
    let autoPath: String?
    let customPathKey: Defaults.Key<String?>

    @Default private var customPath: String?
    @State private var isInstalling = false
    @State private var pathInput = ""

    init(name: String, dependency: PortForwardDependency, autoPath: String?, customPathKey: Defaults.Key<String?>) {
        self.name = name
        self.dependency = dependency
        self.autoPath = autoPath
        self.customPathKey = customPathKey
        self._customPath = Default(customPathKey)
    }

    private var effectivePath: String? {
        if let custom = customPath, !custom.isEmpty, FileManager.default.fileExists(atPath: custom) {
            return custom
        }
        return autoPath
    }

    private var isUsingCustom: Bool {
        if let custom = customPath, !custom.isEmpty, FileManager.default.fileExists(atPath: custom) {
            return true
        }
        return false
    }

    var body: some View {
        SettingsRowContainer {
            VStack(alignment: .leading, spacing: 10) {
                // Title row
                HStack {
                    HStack(spacing: Spacing.sm) {
                        Text(name)
                            .fontWeight(.medium)

                        if !dependency.isRequired {
                            Text("(optional)")
                                .font(.system(size: 12))
                                .foregroundStyle(.tertiary)
                        }
                    }

                    Spacer()

                    if effectivePath != nil {
                        HStack(spacing: Spacing.xs) {
                            Image(systemName: "checkmark.circle.fill")
                                .foregroundStyle(Theme.Colors.statusSuccess)
                            Text("Installed")
                                .font(.system(size: 12))
                                .foregroundStyle(.secondary)
                        }
                    } else {
                        HStack(spacing: Spacing.md) {
                            Image(systemName: "xmark.circle.fill")
                                .foregroundStyle(Theme.Colors.statusError)
                            Text("Not found")
                                .font(.system(size: 12))
                                .foregroundStyle(.secondary)

                            if isInstalling {
                                ProgressView()
                                    .scaleEffect(0.7)
                            } else {
                                Button("Install") {
                                    install()
                                }
                                .buttonStyle(.bordered)
                                .controlSize(.small)
                            }
                        }
                    }
                }

                // Path input
                HStack(spacing: Spacing.md) {
                    TextField("Custom path (leave empty for auto)", text: $pathInput)
                        .textFieldStyle(.roundedBorder)
                        .font(.system(.caption, design: .monospaced))
                        .onAppear {
                            pathInput = customPath ?? ""
                        }
                        .onChange(of: pathInput) { _, newValue in
                            if newValue.isEmpty {
                                Defaults[customPathKey] = nil
                            } else {
                                Defaults[customPathKey] = newValue
                            }
                        }

                    if !pathInput.isEmpty {
                        Button("Clear") {
                            pathInput = ""
                            Defaults[customPathKey] = nil
                        }
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                    }
                }

                // Current path info
                if let path = effectivePath {
                    HStack(spacing: Spacing.xs) {
                        Text("Using:")
                            .font(.system(size: 12))
                            .foregroundStyle(.tertiary)
                        Text(path)
                            .font(.system(.caption, design: .monospaced))
                            .foregroundStyle(.secondary)
                        Text(isUsingCustom ? "(custom)" : "(auto)")
                            .font(.caption2)
                            .foregroundStyle(isUsingCustom ? Theme.Colors.statusWarning : Theme.Colors.neutral)
                    }
                } else if let auto = autoPath {
                    HStack(spacing: Spacing.xs) {
                        Text("Auto-detected:")
                            .font(.system(size: 12))
                            .foregroundStyle(.tertiary)
                        Text(auto)
                            .font(.system(.caption, design: .monospaced))
                            .foregroundStyle(.secondary)
                    }
                }
            }
        }
    }

    private func install() {
        isInstalling = true
        Task {
            _ = await DependencyChecker.shared.checkAndInstallMissing()
            await MainActor.run { isInstalling = false }
        }
    }
}
