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

    var body: some View {
        VStack(spacing: 0) {
            MenuItemButton(title: "Refresh", icon: "arrow.clockwise", shortcut: "R") {
                Task { await state.refreshManually() }
            }

            MenuItemButton(
                title: useTreeView ? "List View" : "Tree View",
                icon: useTreeView ? "list.bullet" : "list.bullet.indent",
                shortcut: "T"
            ) {
                useTreeView.toggle()
            }

            if confirmingKillAll {
                HStack {
                    Text("Kill all \(killAllTargets.count) processes?")
                        .font(.callout)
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
                MenuItemButton(title: "Kill All", icon: "xmark.circle", shortcut: "K", isDestructive: true) {
                    confirmingKillAll = true
                }
                .disabled(killAllTargets.isEmpty)
            }

            Divider()
                .padding(.vertical, Spacing.xs)

            MenuItemButton(title: "Open PortKiller", icon: "macwindow", shortcut: "O") {
                openWindow(id: "main")
                Task { @MainActor in
                    try? await Task.sleep(for: .milliseconds(100))
                    bringMainWindowToFront()
                }
            }

            MenuItemButton(title: "Settings...", icon: "gear", shortcut: ",") {
                state.selectedSidebarItem = .settings
                openWindow(id: "main")
                Task { @MainActor in
                    try? await Task.sleep(for: .milliseconds(100))
                    bringMainWindowToFront()
                }
            }

            MenuItemButton(title: "Quit PortKiller", icon: "power", shortcut: "Q") {
                NSApplication.shared.terminate(nil)
            }
        }
        .padding(.vertical, Spacing.xs)
    }
}

// MARK: - Menu Item Button

/// Styled button component for menu bar actions
struct MenuItemButton: View {
    let title: String
    let icon: String
    var shortcut: String? = nil
    var isDestructive: Bool = false
    let action: () -> Void

    @State private var isHovered = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: Spacing.md) {
                Image(systemName: icon)
                    .frame(width: 16)
                    .foregroundStyle(isDestructive ? Theme.Colors.dangerText : Theme.Colors.muted)
                Text(title)
                    .font(.system(size: 12))
                    .foregroundStyle(isDestructive ? Theme.Colors.dangerText : Theme.Colors.ink)
                Spacer()
                if let shortcut = shortcut {
                    Text("⌘\(shortcut)")
                        .font(.system(size: 11, weight: .medium, design: .monospaced))
                        .foregroundStyle(Theme.Colors.muted)
                }
            }
            .padding(.horizontal, Spacing.lg)
            .frame(minHeight: 30)
            .contentShape(Rectangle())
            .background(RoundedRectangle(cornerRadius: 7).fill(isHovered ? Theme.Colors.surfaceField : Color.clear))
            .padding(.horizontal, Spacing.sm)
        }
        .buttonStyle(.plain)
        .modifier(CommandKey(shortcut))
        .onHover { hovering in
            isHovered = hovering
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

/// ⌘-key for a menu item: the label always showed one, now the key works
private struct CommandKey: ViewModifier {
    let key: Character?

    init(_ shortcut: String?) {
        key = shortcut.flatMap { $0.count == 1 ? $0.lowercased().first : nil }
    }

    func body(content: Content) -> some View {
        if let key {
            content.keyboardShortcut(KeyEquivalent(key), modifiers: .command)
        } else {
            content
        }
    }
}
