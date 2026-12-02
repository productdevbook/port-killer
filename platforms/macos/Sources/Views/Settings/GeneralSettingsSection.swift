/// GeneralSettingsSection - General app preferences
///
/// Displays general settings including:
/// - Launch at login toggle
/// - Background daemon (bundled pkd) toggle
/// - Refresh interval
///
/// - Note: Uses LaunchAtLogin package for login item management.

import SwiftUI
import LaunchAtLogin
import Defaults

struct GeneralSettingsSection: View {
    @Default(.hideSystemProcesses) private var hideSystemProcesses
    @Default(.skipKillConfirmation) private var skipKillConfirmation
    @Default(.runDaemon) private var runDaemon
    @Default(.refreshInterval) private var refreshInterval
    @State private var helperInstalled = PrivilegedHelper.isInstalled
    @State private var helperBusy = false
    @State private var helperError: String?

    var body: some View {
        SettingsGroup("General", icon: "gearshape.fill") {
            SettingsRowContainer {
                LaunchAtLogin.Toggle {
                    VStack(alignment: .leading, spacing: Spacing.xxs) {
                        Text("Launch at Login")
                            .fontWeight(.medium)
                        Text("Start PortKiller when you log in")
                            .font(.system(size: 12))
                            .foregroundStyle(.secondary)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .toggleStyle(.switch)
            }

            if DaemonAgent.isBundled {
                SettingsDivider()

                SettingsToggleRow(
                    title: "Background daemon",
                    subtitle: "Run pkd at login: history, automations and the pk command keep working when the app is closed",
                    isOn: $runDaemon
                )
                .onChange(of: runDaemon) { _, run in
                    DaemonAgent.apply(run)
                }

                SettingsDivider()

                helperRow
            }

			SettingsToggleRow(
				title: "Hide System processes",
				subtitle: "Hide macOS processes from the process list",
				isOn: $hideSystemProcesses
			)

            SettingsDivider()

            SettingsRowContainer {
                HStack {
                    VStack(alignment: .leading, spacing: Spacing.xxs) {
                        Text("Refresh every")
                            .fontWeight(.medium)
                        Text("How often the port list is scanned (with pkd running, changes show at once)")
                            .font(.system(size: 12))
                            .foregroundStyle(.secondary)
                    }

                    Spacer()

                    Picker("", selection: $refreshInterval) {
                        // Keep a value set elsewhere (v3, defaults write) selectable
                        ForEach(Array(Set([2, 5, 10, 30, refreshInterval])).sorted(), id: \.self) { seconds in
                            Text("\(seconds) s").tag(seconds)
                        }
                    }
                    .labelsHidden()
                    .pickerStyle(.segmented)
                    .frame(width: 200)
                }
            }

            SettingsDivider()

            SettingsToggleRow(
                title: "Skip kill confirmation",
                subtitle: "Kill processes immediately without confirmation prompt",
                isOn: $skipKillConfirmation
            )
        }
    }
}

extension GeneralSettingsSection {
    /// Install or remove the root helper that names other users' and
    /// root's processes
    var helperRow: some View {
        SettingsRowContainer {
            HStack {
                VStack(alignment: .leading, spacing: Spacing.xxs) {
                    Text("Root and other users' processes")
                        .fontWeight(.medium)
                    Text(helperError ?? (helperInstalled
                        ? "The helper is installed: every listening port shows its process"
                        : "Ports opened by root or other accounts show no process until a small helper is installed (asks for your password)"))
                        .font(.system(size: 12))
                        .foregroundStyle(helperError == nil ? .secondary : Theme.Colors.statusError)
                }
                Spacer()
                if helperBusy {
                    ProgressView().controlSize(.small)
                } else {
                    Button(helperInstalled ? "Remove" : "Install Helper") {
                        let install = !helperInstalled
                        helperBusy = true
                        Task {
                            let error = await PrivilegedHelper.run(install: install)
                            helperError = error == "cancelled" ? nil : error
                            helperInstalled = PrivilegedHelper.isInstalled
                            helperBusy = false
                        }
                    }
                    .controlSize(.small)
                }
            }
        }
    }
}
