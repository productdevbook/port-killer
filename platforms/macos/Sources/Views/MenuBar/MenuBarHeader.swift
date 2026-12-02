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
            HStack(spacing: Spacing.md) {
                Image(systemName: "magnifyingglass")
                    .foregroundStyle(Theme.Colors.muted)
                    .font(.system(size: 12, weight: .semibold))
                TextField("Port, process, :3000…", text: $searchText)
                    .textFieldStyle(.plain)
                    .font(.system(size: 12))
                if !searchText.isEmpty {
                    Button { searchText = "" } label: {
                        Image(systemName: "xmark.circle.fill")
                            .foregroundStyle(Theme.Colors.muted)
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(.horizontal, 10)
            .frame(height: 32)
            .background(RoundedRectangle(cornerRadius: 8).fill(Theme.Colors.surfaceField))
            Text("\(portCount)")
                .font(.system(size: 12, weight: .bold, design: .monospaced))
                .foregroundStyle(Theme.Colors.muted)
                .padding(.horizontal, 8)
                .frame(height: 32)
                .background(RoundedRectangle(cornerRadius: 8).fill(Theme.Colors.surfaceField))
                .help("Ports listening")
        }
        .padding(.horizontal, Spacing.lg)
        .padding(.top, Spacing.lg)
        .padding(.bottom, Spacing.md)
    }
}
