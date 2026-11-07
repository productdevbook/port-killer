/// MenuBarHeader - Search bar and port count indicator
///
/// Displays a search field for filtering ports and shows the current
/// count of visible ports as a badge.
///
/// - Note: Uses SwiftUI TextField with clear button support.

import SwiftUI

struct MenuBarHeader: View {
    @Binding var searchText: String
    let portCount: Int

    var body: some View {
        HStack(spacing: Spacing.md) {
            Image(systemName: "network")
                .foregroundStyle(.secondary)
            HStack(spacing: Spacing.xs) {
                Image(systemName: "magnifyingglass")
                    .foregroundStyle(.tertiary)
                    .font(.caption)
                TextField("Search...", text: $searchText)
                    .textFieldStyle(.plain)
                    .font(.callout)
                if !searchText.isEmpty {
                    Button { searchText = "" } label: {
                        Image(systemName: "xmark.circle.fill")
                            .foregroundStyle(.tertiary)
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(.horizontal, Spacing.sm)
            .padding(.vertical, Spacing.xs)
            .background(.quaternary)
            .cornerRadius(6)
            Text("\(portCount)")
                .font(.caption2)
                .foregroundStyle(.secondary)
                .padding(.horizontal, 5)
                .padding(.vertical, Spacing.xxs)
                .background(.tertiary.opacity(0.3))
                .clipShape(Capsule())
        }
        .padding(.horizontal, 10)
        .padding(.vertical, Spacing.md)
    }
}
