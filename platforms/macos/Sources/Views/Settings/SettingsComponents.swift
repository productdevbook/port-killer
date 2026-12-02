/// SettingsComponents - Reusable UI components for settings
///
/// Provides consistent styling for settings sections:
/// - SettingsGroup: Container with icon and title
/// - SettingsRowContainer: Padding wrapper for rows
/// - SettingsToggleRow: Toggle with title and subtitle
/// - SettingsButtonRow: Button with icon and description
/// - SettingsLinkRow: External link with arrow indicator
/// - SettingsDivider: Indented divider line
///
/// - Note: All components follow macOS Big Sur+ design patterns.

import SwiftUI

// MARK: - Settings Group

/// Container for a section of related settings with icon and title
struct SettingsGroup<Content: View>: View {
    let title: String
    let icon: String
    let content: Content

    init(_ title: String, icon: String, @ViewBuilder content: () -> Content) {
        self.title = title
        self.icon = icon
        self.content = content()
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: Spacing.md) {
                Image(systemName: icon)
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(Theme.Colors.muted)
                Text(title)
                    .font(.system(size: 15, weight: .bold))
            }

            VStack(spacing: 0) { content }
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(Theme.Colors.surfaceCard)
                .clipShape(RoundedRectangle(cornerRadius: Radius.card, style: .continuous))
                .overlay(RoundedRectangle(cornerRadius: Radius.card, style: .continuous).strokeBorder(Theme.Colors.border, lineWidth: 1))
        }
    }
}

// MARK: - Row Container

/// Wrapper that adds consistent padding to settings rows
struct SettingsRowContainer<Content: View>: View {
    let content: Content

    init(@ViewBuilder content: () -> Content) {
        self.content = content()
    }

    var body: some View {
        content
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 14)
            .padding(.vertical, Spacing.md)
            .frame(minHeight: 56)
    }
}

// MARK: - Toggle Row

/// Toggle row with title and subtitle text
struct SettingsToggleRow: View {
    let title: String
    let subtitle: String
    @Binding var isOn: Bool

    var body: some View {
        SettingsRowContainer {
            Toggle(isOn: $isOn) {
                VStack(alignment: .leading, spacing: Spacing.xxs) {
                    Text(title)
                        .font(.system(size: 13, weight: .semibold))
                    Text(subtitle)
                        .font(.system(size: 12))
                        .foregroundStyle(Theme.Colors.muted)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .toggleStyle(.switch)
        }
    }
}

// MARK: - Button Row

/// Button row with icon, title, subtitle, and action
struct SettingsButtonRow: View {
    let title: String
    let subtitle: String
    let icon: String
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            SettingsRowContainer {
                HStack(spacing: Spacing.lg) {
                    Image(systemName: icon)
                        .font(.title3)
                        .foregroundStyle(.secondary)
                        .frame(width: 24)

                    VStack(alignment: .leading, spacing: Spacing.xxs) {
                        Text(title)
                            .font(.system(size: 13, weight: .semibold))
                        Text(subtitle)
                            .font(.system(size: 12))
                            .foregroundStyle(Theme.Colors.muted)
                    }

                    Spacer()

                    Image(systemName: "arrow.up.forward")
                        .font(.system(size: 12))
                        .foregroundStyle(.tertiary)
                }
            }
        }
        .buttonStyle(.plain)
    }
}

// MARK: - Link Row

/// External link row with icon, title, subtitle, and arrow indicator
struct SettingsLinkRow: View {
    let title: String
    let subtitle: String
    let icon: String
    let url: String

    var body: some View {
        Link(destination: URL(string: url)!) {
            SettingsRowContainer {
                HStack(spacing: Spacing.lg) {
                    Image(systemName: icon)
                        .font(.title3)
                        .foregroundStyle(.secondary)
                        .frame(width: 24)

                    VStack(alignment: .leading, spacing: Spacing.xxs) {
                        Text(title)
                            .font(.system(size: 13, weight: .semibold))
                        Text(subtitle)
                            .font(.system(size: 12))
                            .foregroundStyle(Theme.Colors.muted)
                    }

                    Spacer()

                    Image(systemName: "arrow.up.forward")
                        .font(.system(size: 12))
                        .foregroundStyle(.tertiary)
                }
            }
        }
        .buttonStyle(.plain)
    }
}

// MARK: - Divider

/// Indented divider for separating settings rows
struct SettingsDivider: View {
    var body: some View {
        Divider()
            .overlay(Theme.Colors.divider)
            .padding(.leading, 50)
    }
}
