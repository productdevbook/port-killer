import SwiftUI
import Defaults
import LaunchAtLogin
import KeyboardShortcuts
@preconcurrency import UserNotifications

struct OnboardingSetupStep: View {
    @State private var notificationStatus: UNAuthorizationStatus = .notDetermined
    @Default(.runDaemon) private var runDaemon

    var body: some View {
        VStack(alignment: .leading, spacing: 20) {
            Text("Quick Setup")
                .font(.system(size: 24, weight: .bold))
                .padding(.bottom, Spacing.xs)

            // Launch at Login
            VStack(alignment: .leading, spacing: Spacing.md) {
                LaunchAtLogin.Toggle {
                    VStack(alignment: .leading, spacing: Spacing.xxs) {
                        Text("Launch at Login")
                            .fontWeight(.medium)
                        Text("Start PortKiller when you log in")
                            .font(.callout)
                            .foregroundStyle(.secondary)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .toggleStyle(.switch)
            }
            .padding(Spacing.lg)
            .background(Theme.Colors.surfaceCard)
            .clipShape(RoundedRectangle(cornerRadius: 10))

            // Background daemon (only in the app bundle, which carries pkd)
            if DaemonAgent.isBundled {
                VStack(alignment: .leading, spacing: Spacing.md) {
                    Toggle(isOn: $runDaemon) {
                        VStack(alignment: .leading, spacing: Spacing.xxs) {
                            Text("Background Daemon")
                                .fontWeight(.medium)
                            Text("Keep history, automations and tunnels running with the app closed, and use `pk` in the terminal")
                                .font(.callout)
                                .foregroundStyle(.secondary)
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                    }
                    .toggleStyle(.switch)
                    .onChange(of: runDaemon) { _, run in
                        DaemonAgent.apply(run)
                    }
                }
                .padding(Spacing.lg)
                .background(Theme.Colors.surfaceCard)
                .clipShape(RoundedRectangle(cornerRadius: 10))
            }

            // Notifications
            VStack(alignment: .leading, spacing: Spacing.md) {
                HStack {
                    VStack(alignment: .leading, spacing: Spacing.xxs) {
                        Text("Notifications")
                            .fontWeight(.medium)
                        Text("Get notified when watched ports change state or an automation fires")
                            .font(.callout)
                            .foregroundStyle(.secondary)
                    }

                    Spacer()

                    if notificationStatus == .authorized {
                        HStack(spacing: Spacing.xs) {
                            Image(systemName: "checkmark.circle.fill")
                                .foregroundStyle(Theme.Colors.statusSuccess)
                            Text("Enabled")
                                .font(.callout)
                                .foregroundStyle(Theme.Colors.statusSuccess)
                        }
                    } else if notificationStatus == .denied {
                        Button("Open Settings") {
                            if let bundleId = Bundle.main.bundleIdentifier {
                                let url = URL(string: "x-apple.systempreferences:com.apple.Notifications-Settings.extension?id=\(bundleId)")!
                                NSWorkspace.shared.open(url)
                            }
                        }
                        .buttonStyle(.pk(.secondary))
                    } else {
                        Button("Enable") {
                            requestPermission()
                        }
                        .buttonStyle(.pk(.primary))
                    }
                }
            }
            .padding(Spacing.lg)
            .background(Theme.Colors.surfaceCard)
            .clipShape(RoundedRectangle(cornerRadius: 10))

            // Keyboard Shortcut
            VStack(alignment: .leading, spacing: Spacing.md) {
                HStack {
                    VStack(alignment: .leading, spacing: Spacing.xxs) {
                        Text("Global Shortcut")
                            .fontWeight(.medium)
                        Text("Open PortKiller from anywhere")
                            .font(.callout)
                            .foregroundStyle(.secondary)
                    }

                    Spacer()

                    KeyboardShortcuts.Recorder(for: .toggleMainWindow)
                        .frame(width: 150)
                }
            }
            .padding(Spacing.lg)
            .background(Theme.Colors.surfaceCard)
            .clipShape(RoundedRectangle(cornerRadius: 10))

            Spacer()
        }
        .padding(32)
        .task {
            await checkNotificationStatus()
        }
    }

    private func requestPermission() {
        Task {
            _ = await NotificationService.shared.requestPermission()
            await checkNotificationStatus()
        }
    }

    private func checkNotificationStatus() async {
        guard Bundle.main.bundlePath.hasSuffix(".app") else { return }
        let settings = await UNUserNotificationCenter.current().notificationSettings()
        notificationStatus = settings.authorizationStatus
    }
}
