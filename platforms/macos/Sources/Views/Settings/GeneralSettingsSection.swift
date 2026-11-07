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

    var body: some View {
        SettingsGroup("General", icon: "gearshape.fill") {
            SettingsRowContainer {
                LaunchAtLogin.Toggle {
                    VStack(alignment: .leading, spacing: Spacing.xxs) {
                        Text("Launch at Login")
                            .fontWeight(.medium)
                        Text("Start PortKiller when you log in")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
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
                            .font(.caption)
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
