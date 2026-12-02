/// MenuBarActions - Action buttons at bottom of menu bar
///
/// Provides menu items for:
/// - Opening main window
/// - Refresh, view toggle
/// - Kill all processes
/// - Settings and quit actions
///
/// - Note: Uses MenuItemButton for consistent styling.
/// - Important: Handles window activation for menu bar apps.

import SwiftUI

struct MenuBarActions: View {
    @Binding var confirmingKillAll: Bool
    @Binding var useTreeView: Bool
    @Bindable var state: AppState
    /// What the list shows (search and system-process filter applied):
    /// Kill All acts on exactly these
    let visiblePorts: [PortInfo]
    let openWindow: OpenWindowAction

    private var killAllTargets: [PortInfo] {
        visiblePorts.filter { $0.isActive && $0.pid > 0 }
    }

    private func showWindow() {
        openWindow(id: "main")
        Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(100))
            bringMainWindowToFront()
        }
    }

    private var lastEvent: PKDEvent? { state.activity.first }

    var body: some View {
        VStack(spacing: 0) {
            if let event = lastEvent {
                (Text(event.date, format: .dateTime.hour().minute())
                    .font(.system(size: 11, weight: .bold, design: .monospaced))
                    .foregroundColor(Theme.Colors.statusWarning)
                 + Text("  \(event.text)")
                    .font(.system(size: 11))
                    .foregroundColor(Theme.Colors.muted))
                    .lineLimit(1)
                    .truncationMode(.tail)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, Spacing.lg)
                    .padding(.top, Spacing.md)
            }

            if confirmingKillAll {
                HStack {
                    Text("Kill all \(killAllTargets.count) processes?")
                        .font(.system(size: 12))
                    Spacer()
                    Button("Kill") {
                        let targets = killAllTargets
                        Task { await state.killAll(targets) }
                        confirmingKillAll = false
                    }
                    .buttonStyle(.pk(.destructive))
                    Button("Cancel") { confirmingKillAll = false }
                        .buttonStyle(.pk(.secondary))
                }
                .padding(.horizontal, Spacing.lg)
                .padding(.vertical, Spacing.sm)
            } else {
                HStack(spacing: 2) {
                    FooterButton(title: "Refresh", icon: "arrow.clockwise", shortcut: "r") {
                        Task { await state.refreshManually() }
                    }
                    FooterButton(
                        title: useTreeView ? "List View" : "Tree View",
                        icon: useTreeView ? "list.bullet" : "list.bullet.indent",
                        shortcut: "t"
                    ) {
                        useTreeView.toggle()
                    }
                    FooterButton(title: "Kill All", icon: "xmark.circle", shortcut: "k", isDestructive: true) {
                        confirmingKillAll = true
                    }
                    .disabled(killAllTargets.isEmpty)

                    Spacer()

                    if state.daemonAvailable {
                        FooterButton(title: "Activity", icon: "waveform.path.ecg", shortcut: nil) {
                            state.selectedSidebarItem = .activity
                            showWindow()
                        }
                    }
                    FooterButton(title: "Open PortKiller", icon: "macwindow", shortcut: "o") { showWindow() }
                    FooterButton(title: "Settings…", icon: "gearshape", shortcut: ",") {
                        state.selectedSidebarItem = .settings
                        showWindow()
                    }
                    FooterButton(title: "Quit PortKiller", icon: "power", shortcut: "q") {
                        NSApplication.shared.terminate(nil)
                    }
                }
                .padding(.horizontal, Spacing.sm)
                .padding(.vertical, Spacing.sm)
            }
        }
    }
}

/// 30x30 icon button for the popover footer, with a tooltip and its ⌘ key.
struct FooterButton: View {
    let title: String
    let icon: String
    var shortcut: Character?
    var isDestructive = false
    let action: () -> Void

    @State private var isHovered = false

    var body: some View {
        let button = Button(action: action) {
            Image(systemName: icon)
                .font(.system(size: 14, weight: .medium))
                .foregroundStyle(isDestructive ? Theme.Colors.dangerText : Theme.Colors.chipLocal.fg)
                .frame(width: 30, height: 30)
                .background(RoundedRectangle(cornerRadius: 7).fill(isHovered ? Theme.Colors.surfaceField : Color.clear))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { isHovered = $0 }
        .help(shortcut.map { "\(title) (⌘\(String($0).uppercased()))" } ?? title)
        .accessibilityLabel(title)

        if let shortcut {
            button.keyboardShortcut(KeyEquivalent(shortcut), modifiers: .command)
        } else {
            button
        }
    }
}

// MARK: - Helper Functions

/// Brings the main window to front for menu bar apps
@MainActor
private func bringMainWindowToFront() {
    // For menu bar apps, we need to set activation policy to regular temporarily
    NSApp.setActivationPolicy(.regular)
    NSApp.activate(ignoringOtherApps: true)

    // Find the main window (not menu bar extra)
    for window in NSApp.windows {
        // Skip menu bar extra windows
        if window.level == .popUpMenu || window.level == .statusBar {
            continue
        }
        if window.canBecomeMain {
            window.makeKeyAndOrderFront(nil)
            window.orderFrontRegardless()
            return
        }
    }
}

